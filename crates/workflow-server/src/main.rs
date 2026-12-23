use anyhow::{Context, Result};
use clap::Parser;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tracing_subscriber::EnvFilter;
use workflow_core::{validate_isolation, Config};
use workflow_server::{AppState, Runner, WorkflowState};

#[derive(Debug, Parser)]
#[command(
    name = "workflow-server",
    version,
    about = "Serveur d'orchestration Rust"
)]
struct Cli {
    /// Fichier TOML. Les secrets sont surchargés par l'environnement.
    #[arg(long, global = true, default_value = "config/config.toml")]
    config: PathBuf,

    /// Valide la configuration, les chemins et la base sans ouvrir le port.
    #[arg(long)]
    check: bool,
}

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    // Le lanceur redirige stderr vers un fichier : désactiver les séquences
    // ANSI dans ce cas, tout en gardant la couleur en exécution manuelle.
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .init();

    let cli = Cli::parse();
    let config = Config::load(&cli.config)
        .with_context(|| format!("chargement de {}", cli.config.display()))?;
    config.validate_server()?;
    validate_isolation(&config)?;
    let resolved = config.resolved_paths();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        config = %cli.config.display(),
        host = %config.server.host,
        port = config.server.port,
        base = %resolved.base.display(),
        projets = %resolved.projects.display(),
        logs = %resolved.logs.display(),
        telechargements = %resolved.downloads.display(),
        history_db = %resolved.history_db.display(),
        webhook_enabled = config.webhook.enabled,
        webhook_interval_s = config.webhook.interval_s,
        webhook_dry_run = config.webhook.dry_run,
        hardware_lock = %config.hardware.lock_path.display(),
        "configuration serveur chargée"
    );
    if config.server.allow_remote {
        tracing::warn!(
            host = config.server.host.as_str(),
            "server.allow_remote = true : exposition hors loopback autorisée derrière un reverse proxy authentifiant (server.reverse_proxy_auth = true)"
        );
    }

    let state = Arc::new(WorkflowState::new());
    let runner = Runner::new(config.clone(), cli.config.clone(), state)
        .with_context(|| "initialisation de l'orchestrateur")?;
    runner.check_ready()?;
    let workflow_state = runner.state().clone();

    let history_count = runner.db().repository().count()?;
    workflow_ingest::validate_monitor_startup(&config, history_count)?;

    if cli.check {
        let resolved = config.resolved_paths();
        println!(
            "{}",
            format_check_report(&config, &resolved, history_count, runner.cli_path())
        );
        return Ok(());
    }

    tracing::info!(
        history_count,
        workflow_cli = %runner.cli_path().display(),
        "orchestrateur prêt"
    );
    let state = AppState::new(runner)?;
    // Ouvrir le socket avant de démarrer le moniteur webhook afin de ne lancer
    // aucun sondage réseau si le port est déjà occupé.
    let (listener, address) = bind_listener(&config.server.host, config.server.port).await?;
    let monitor = state.ingestion.spawn_monitor();
    let app = workflow_server::router(state);
    tracing::info!("workflow-server à l'écoute sur http://{address}");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(monitor, workflow_state))
        .await
        .context("serveur HTTP arrêté en erreur")
}

async fn bind_listener(host: &str, port: u16) -> Result<(tokio::net::TcpListener, String)> {
    let address = listen_address(host, port);
    let listener = tokio::net::TcpListener::bind((host, port))
        .await
        .with_context(|| format!("écoute impossible sur {address}"))?;
    Ok((listener, address))
}

fn listen_address(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn format_check_report(
    config: &Config,
    resolved: &workflow_core::ResolvedPaths,
    history_count: u64,
    cli_path: &std::path::Path,
) -> String {
    format!(
        "configuration server valide\n  port: {}\n  base: {}\n  db: {}\n  projets: {}\n  logs: {}\n  téléchargements: {}\n  source_step1: {}\n  historique: {} URL(s)\n  webhook: {}\n  dry-run: {}\n  verrou: {}\n  cli: {}\n  step3_tflite: {}\n  step3_edgetpu: {}\n  step4_tflite: {}\n  step4_edgetpu: {}",
        config.server.port,
        resolved.base.display(),
        resolved.history_db.display(),
        resolved.projects.display(),
        resolved.logs.display(),
        resolved.downloads.display(),
        config.step1_source_dir().display(),
        history_count,
        if config.webhook.enabled {
            "activé"
        } else {
            "désactivé"
        },
        if config.webhook.dry_run { "oui" } else { "non" },
        config.hardware.lock_path.display(),
        cli_path.display(),
        config.steps.step3.tflite.display(),
        config.steps.step3.edgetpu.display(),
        config.steps.step4.tflite.display(),
        config.steps.step4.edgetpu.display()
    )
}

#[cfg(unix)]
async fn shutdown_signal(monitor: workflow_ingest::MonitorHandle, state: Arc<WorkflowState>) {
    use tokio::signal::unix::{signal, SignalKind};
    let mut terminate = match signal(SignalKind::terminate()) {
        Ok(signal) => signal,
        Err(error) => {
            tracing::warn!("SIGTERM indisponible ({error}), attente de Ctrl+C");
            let _ = tokio::signal::ctrl_c().await;
            stop_runs_and_monitor(state, monitor).await;
            return;
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
    stop_runs_and_monitor(state, monitor).await;
}

#[cfg(not(unix))]
async fn shutdown_signal(monitor: workflow_ingest::MonitorHandle, state: Arc<WorkflowState>) {
    let _ = tokio::signal::ctrl_c().await;
    stop_runs_and_monitor(state, monitor).await;
}

async fn stop_runs_and_monitor(state: Arc<WorkflowState>, monitor: workflow_ingest::MonitorHandle) {
    tracing::info!("arrêt demandé");
    state.request_stop_all();
    if !state.wait_until_idle(Duration::from_secs(5)).await {
        tracing::warn!("arrêt gracieux dépassé : SIGKILL des groupes de processus");
        state.force_kill_all();
        if !state.wait_until_idle(Duration::from_secs(2)).await {
            tracing::error!("des sous-processus sont encore actifs après SIGKILL");
        }
    }
    monitor.stop().await;
}

#[cfg(test)]
mod tests {
    use super::{bind_listener, format_check_report};
    use workflow_core::Config;

    #[test]
    fn check_report_exposes_resolved_paths_for_switch() {
        // Given: la configuration par défaut et des chemins résolus.
        // When:  le rapport texte de --check est formaté.
        // Then:  le script switch-rust lit les chemins sans parser le TOML.
        let config = Config::default();
        let resolved = config.resolved_paths();
        let report = format_check_report(&config, &resolved, 0, std::path::Path::new("cli"));
        for expected in [
            "  port: ",
            "  source_step1: ",
            "  cli: cli",
            "  step3_tflite: ",
            "  step3_edgetpu: ",
            "  step4_tflite: ",
            "  step4_edgetpu: ",
        ] {
            assert!(
                report.contains(expected),
                "ligne attendue absente: {expected}"
            );
        }
    }

    #[tokio::test]
    async fn bind_listener_reports_occupied_port() {
        // Given: un socket déjà en écoute sur loopback.
        let (occupied, _) = bind_listener("127.0.0.1", 0)
            .await
            .expect("le port éphémère doit pouvoir être lié");
        let port = occupied
            .local_addr()
            .expect("adresse locale attendue")
            .port();

        // When: une seconde écoute cible le même port.
        let err = bind_listener("127.0.0.1", port)
            .await
            .expect_err("le port occupé doit échouer");

        // Then: l'erreur mentionne explicitement l'adresse impossible à écouter.
        let message = format!("{err:#}");
        assert!(
            message.contains(&format!("écoute impossible sur 127.0.0.1:{port}")),
            "message inattendu: {message}"
        );
    }
}
