//! Sous-commandes `step6` : pré-traitement After Effects.

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;
use workflow_core::Config;
use workflow_steps::step6::{
    build_ae_payload_file, run_step6_batch, AeOptions, SegmentConfig, Step6BatchOptions,
};

use super::missions::template_bypass;

#[derive(Debug, Args)]
pub(crate) struct Step6Args {
    #[command(subcommand)]
    command: Step6Command,
}

#[derive(Debug, Subcommand)]
enum Step6Command {
    /// Construit tous les `_ae.json` d'un répertoire (mode orchestrateur).
    Project {
        /// Dossier contenant les projets (`projets_extraits`).
        #[arg(long)]
        work_dir: PathBuf,
        /// Filtre les dossiers projet par mot-clé (vide = tous).
        #[arg(long)]
        keyword: Option<String>,
    },
    /// Construit `<stem>_ae.json` à partir du tracking, de l'audio et du CSV.
    Build {
        #[arg(long)]
        tracking: PathBuf,
        /// Par défaut : `<stem>_ae.json`.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Par défaut : `<stem>_audio.json` à côté du tracking.
        #[arg(long)]
        audio: Option<PathBuf>,
        /// Par défaut : `<stem>.csv` à côté du tracking.
        #[arg(long)]
        csv: Option<PathBuf>,
    },
}

pub(crate) fn default_ae_output(tracking: &std::path::Path) -> PathBuf {
    let name = tracking
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let lower = name.to_ascii_lowercase();
    if lower.ends_with("_ae.json") {
        return tracking.to_path_buf();
    }
    let stem = if lower.ends_with("_tracking.json") {
        &name[..name.len() - "_tracking.json".len()]
    } else if lower.ends_with(".json") {
        &name[..name.len() - ".json".len()]
    } else {
        name
    };
    tracking.with_file_name(format!("{stem}_ae.json"))
}

pub(crate) fn run(config: &Config, args: Step6Args) -> Result<ExitCode> {
    match args.command {
        Step6Command::Project { work_dir, keyword } => {
            let report = run_step6_batch(&Step6BatchOptions {
                work_dir,
                keyword: keyword.unwrap_or_else(|| config.steps.filter.keyword.clone()),
                docs_subfolder: config.steps.filter.docs_subfolder.clone(),
                segment: SegmentConfig {
                    spread_threshold: f64::from(config.steps.step6.spread_threshold),
                    confidence_weight: config.steps.step6.confidence_weight,
                },
                skip_preserved_mov: config.steps.step1.skip_preserved_mov,
                preserved_mov_names: if config.steps.step1.preserved_mov_names.is_empty() {
                    vec!["m6+.mov".into()]
                } else {
                    config.steps.step1.preserved_mov_names.clone()
                },
                ffprobe: config.steps.step2.ffprobe.clone(),
                bypass: template_bypass(config, false),
            })?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if !report.success() {
                anyhow::bail!("STEP6: {} fichier(s) en échec", report.failures.len());
            }
        }
        Step6Command::Build {
            tracking,
            output,
            audio,
            csv,
        } => {
            let output = output.unwrap_or_else(|| default_ae_output(&tracking));
            let options = AeOptions {
                audio,
                csv,
                config: SegmentConfig {
                    spread_threshold: f64::from(config.steps.step6.spread_threshold),
                    confidence_weight: config.steps.step6.confidence_weight,
                },
            };
            let payload = build_ae_payload_file(&tracking, &output, &options)
                .with_context(|| format!("pré-traitement AE de {}", tracking.display()))?;
            println!(
                "{}",
                serde_json::json!({
                    "output": output,
                    "written": payload.is_some()
                })
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}
