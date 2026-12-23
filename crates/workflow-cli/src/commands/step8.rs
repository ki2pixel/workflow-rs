//! Sous-commande `step8` : génération des projets EffectCraft et
//! post-traitement A5/A6/A7.

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;
use workflow_core::Config;
use workflow_steps::post::PostOptions;
use workflow_steps::step8::{run_step8, Step8Options};

use super::missions::{load_missions_for_folders, mission_folders_for_step8};

#[derive(Debug, Args)]
pub(crate) struct Step8Args {
    #[command(subcommand)]
    command: Step8Command,
}

#[derive(Debug, Subcommand)]
enum Step8Command {
    /// Exécute le panel MediaSolution via `effectcraft-cli` en headless.
    Run {
        /// Manifeste STEP7. Par défaut : le plus récent de `logs/step7`.
        #[arg(long)]
        manifest: Option<PathBuf>,
        /// Dossier projet à traiter (répétable ; court-circuite le manifeste).
        #[arg(long = "folder")]
        folders: Vec<PathBuf>,
        /// Exécutable effectcraft-cli (défaut : configuration STEP8).
        #[arg(long)]
        cli: Option<PathBuf>,
        /// Panel `MediaSolution.jsx` (défaut : configuration STEP8).
        #[arg(long)]
        panel_jsx: Option<PathBuf>,
        /// Fichier `mediasolution_ec.json` du panel.
        #[arg(long)]
        config_json: Option<PathBuf>,
        /// Par défaut : `paths.logs`.
        #[arg(long)]
        logs_dir: Option<PathBuf>,
        /// Timeout interne en secondes (0 désactive ; défaut : configuration STEP8).
        #[arg(long)]
        timeout_s: Option<u64>,
        /// Génère le driver et affiche les dossiers sans lancer EffectCraft.
        #[arg(long)]
        dry_run: bool,
        /// Désactive le post-traitement A5/A6/A7 après EffectCraft.
        #[arg(long)]
        no_post: bool,
        /// Active le bypass direct des vidéos du template.
        #[arg(long)]
        direct: bool,
        /// Isole totalement du proxy email : aucune requête, aucune mission.
        #[arg(long)]
        no_email: bool,
        /// Résout la mission pour l'audit mais n'injecte aucun calque A7.
        #[arg(long)]
        no_mission_overlay: bool,
    },
}

pub(crate) fn run(config: &Config, args: Step8Args) -> Result<ExitCode> {
    match args.command {
        Step8Command::Run {
            manifest,
            folders,
            cli,
            panel_jsx,
            config_json,
            logs_dir,
            timeout_s,
            dry_run,
            no_post,
            direct,
            no_email,
            no_mission_overlay,
        } => {
            let resolved = config.resolved_paths();
            let logs_dir = logs_dir.unwrap_or(resolved.logs);
            let cli = cli.unwrap_or_else(|| config.steps.step8.cli.clone());
            let panel_jsx = panel_jsx
                .unwrap_or_else(|| config.resolve_config_path(&config.steps.step8.panel_jsx));
            let configured_panel_config = &config.steps.step8.panel_config;
            let panel_config = config_json.or_else(|| {
                (!configured_panel_config.as_os_str().is_empty())
                    .then(|| config.resolve_config_path(configured_panel_config))
            });
            let cwd = std::env::current_dir().context("répertoire courant introuvable")?;
            let mut post = PostOptions::from_config(config, &config.steps.step8.docs_subfolder);
            if no_post {
                post.enabled = false;
            }
            if direct {
                post.direct = true;
            }
            if no_mission_overlay {
                post.mission_overlay = false;
            }
            let mission_folders =
                mission_folders_for_step8(&folders, manifest.as_deref(), &logs_dir);
            if !no_email {
                let global_fallback = post.a7_global_fallback;
                post.missions =
                    load_missions_for_folders(config, &mission_folders, global_fallback);
            }
            let options = Step8Options {
                manifest,
                folders,
                cli,
                panel_jsx,
                panel_config,
                docs_subfolder: config.steps.step8.docs_subfolder.clone(),
                logs_dir,
                cwd,
                dry_run,
                max_drivers_kept: config.steps.step8.max_drivers_kept,
                timeout_s: timeout_s.unwrap_or(config.steps.step8.timeout_s),
                post,
            };
            let outcome = run_step8(&options).context("exécution de STEP8")?;
            let post_failed = outcome
                .post
                .as_ref()
                .is_some_and(|summary| !summary.failures.is_empty());
            println!("{}", serde_json::to_string_pretty(&outcome)?);
            if !outcome.success {
                return Ok(crate::failure_exit_code(outcome.exit_code));
            }
            if post_failed {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
