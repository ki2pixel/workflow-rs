//! Point d'entrée opérationnel unique du pipeline `workflow-rs` (16
//! sous-commandes : config, history, webhook, email, download, step1–step8,
//! post, qa et retention). Aucun fallback Python.
//!
//! Voir aussi `docs/guide/cli.md`.

mod cli;
mod commands;

use anyhow::{Context, Result};
use clap::Parser;
use std::io::IsTerminal;
use std::process::ExitCode;
use tracing_subscriber::EnvFilter;
use workflow_core::Config;

use crate::cli::{Cli, Command};

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// Borne un code de sortie d'échec dans `1..=255`.
///
/// Un code nul ou négatif ne doit jamais transformer un échec en succès, et
/// un code multiple de 256 ne doit pas être tronqué modulo 256 par le noyau.
fn bounded_exit_code(code: i32) -> u8 {
    if code <= 0 {
        1
    } else {
        code.min(255) as u8
    }
}

fn failure_exit_code(code: i32) -> ExitCode {
    ExitCode::from(bounded_exit_code(code))
}

fn run() -> Result<ExitCode> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,ort=error")),
        )
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .init();

    let cli = Cli::parse();
    #[cfg(unix)]
    if matches!(
        &cli.command,
        Command::Step1(_) | Command::Step2(_) | Command::Step3(_) | Command::Step4(_)
    ) {
        // STEP8 installe son propre gestionnaire (double SIGTERM) : ne pas le
        // remplacer ici.
        workflow_steps::process::install_shutdown_handler();
    }
    let config = Config::load(&cli.config)
        .with_context(|| format!("chargement de {}", cli.config.display()))?;
    config.validate_common()?;
    workflow_core::validate_isolation(&config)?;

    match cli.command {
        Command::Config(args) => commands::config::run(&config, &cli.config, args),
        Command::History(args) => commands::history::run(&config, args),
        Command::Webhook(args) => commands::webhook::run(&config, args),
        Command::Email(args) => commands::email::run(&config, args),
        Command::Download(args) => commands::download::run(&config, args),
        Command::Step1(args) => commands::step1::run(&config, args),
        Command::Step2(args) => commands::step2::run(&config, args),
        #[cfg(unix)]
        Command::Step3(args) => commands::step3::run(&config, args),
        #[cfg(unix)]
        Command::Step4(args) => commands::step4::run(&config, args),
        Command::Step5(args) => commands::step5::run(&config, args),
        Command::Step6(args) => commands::step6::run(&config, args),
        Command::Step7(args) => commands::step7::run(&config, args),
        Command::Step8(args) => commands::step8::run(&config, args),
        Command::Post(args) => commands::post::run(&config, args),
        Command::Qa(args) => commands::qa::run(&config, args),
        Command::Retention(args) => commands::retention::run(&config, args),
    }
}

#[cfg(test)]
mod tests {
    use super::{bounded_exit_code, Cli, Command};
    use clap::Parser;
    use std::path::PathBuf;

    #[test]
    fn given_config_check_when_parsed_then_global_config_applies() {
        let cli = Cli::try_parse_from([
            "workflow-cli",
            "--config",
            "/tmp/isolated.toml",
            "config",
            "check",
        ])
        .unwrap();
        assert_eq!(cli.config, PathBuf::from("/tmp/isolated.toml"));
        assert!(matches!(cli.command, Command::Config(_)));
    }

    #[test]
    fn given_no_subcommand_when_parsed_then_rejected() {
        assert!(Cli::try_parse_from(["workflow-cli"]).is_err());
    }

    #[test]
    fn given_unknown_step_when_parsed_then_rejected() {
        assert!(Cli::try_parse_from(["workflow-cli", "step9"]).is_err());
    }

    #[test]
    fn given_default_invocation_when_parsed_then_relative_config_is_used() {
        let cli = Cli::try_parse_from(["workflow-cli", "config", "show"]).unwrap();
        assert_eq!(cli.config, PathBuf::from("config/config.toml"));
    }

    #[test]
    fn failure_exit_codes_are_bounded_without_zero_truncation() {
        assert_eq!(bounded_exit_code(0), 1);
        assert_eq!(bounded_exit_code(-1), 1);
        assert_eq!(bounded_exit_code(143), 143);
        assert_eq!(bounded_exit_code(256), 255);
        assert_eq!(bounded_exit_code(1024), 255);
    }
}
