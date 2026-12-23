//! Sous-commande `step1` : extraction des archives et normalisation vidéo.

use anyhow::Result;
use clap::{Args, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;
use workflow_core::Config;
use workflow_steps::step1::{run_normalize_only, run_step1, Step1Options};

#[derive(Debug, Args)]
pub(crate) struct Step1Args {
    #[command(subcommand)]
    command: Step1Command,
}

#[derive(Debug, Subcommand)]
enum Step1Command {
    /// Extrait les nouvelles archives puis normalise les projets.
    Run {
        /// Remplace `steps.step1.source_dir`.
        #[arg(long)]
        source_dir: Option<PathBuf>,
        /// Désactive la suppression des archives après succès.
        #[arg(long)]
        keep_archives: bool,
    },
    /// Normalise les projets déjà extraits (rattrapage).
    NormalizeOnly {
        /// Ré-encode aussi les vidéos déjà conformes.
        #[arg(long)]
        force: bool,
    },
}

pub(crate) fn run(config: &Config, args: Step1Args) -> Result<ExitCode> {
    match args.command {
        Step1Command::Run {
            source_dir,
            keep_archives,
        } => {
            let mut options = Step1Options::from_config(config, source_dir)?;
            if keep_archives {
                options.delete_archive = false;
            }
            let report = run_step1(&options)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if !report.success() {
                anyhow::bail!(
                    "STEP1: {} archive(s) en échec, {} vidéo(s) non normalisée(s)",
                    report.failed,
                    report.normalization.failed
                );
            }
        }
        Step1Command::NormalizeOnly { force } => {
            let mut options = Step1Options::from_config(config, None)?;
            options.force_normalize = force;
            let summary = run_normalize_only(&options)?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
            if !summary.is_success() {
                anyhow::bail!("STEP1: {} vidéo(s) non normalisée(s)", summary.failed);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
