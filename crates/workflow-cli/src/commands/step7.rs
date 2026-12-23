//! Sous-commande `step7` : finalisation et archivage des projets.

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use serde_json::json;
use std::path::PathBuf;
use std::process::ExitCode;
use workflow_core::Config;
use workflow_steps::step7::{
    finalize_work_dir, find_projects_to_finalize, FinalizeMode, Step7Options,
};

use super::missions::template_bypass_with;

#[derive(Debug, Args)]
pub(crate) struct Step7Args {
    #[command(subcommand)]
    command: Step7Command,
}

#[derive(Debug, Subcommand)]
enum Step7Command {
    /// Archive, copie et publie les projets prêts vers la destination finale.
    Finalize {
        /// Par défaut : `paths.projects`.
        #[arg(long)]
        work_dir: Option<PathBuf>,
        /// Par défaut : `paths.finalized` (`/mnt/cache`).
        #[arg(long)]
        output_dir: Option<PathBuf>,
        /// Par défaut : `paths.archives`.
        #[arg(long)]
        archives_dir: Option<PathBuf>,
        /// Par défaut : `paths.logs`.
        #[arg(long)]
        logs_dir: Option<PathBuf>,
        /// `lenient` (défaut), `strict` ou `videos`.
        #[arg(long)]
        mode: Option<String>,
        /// Ne traiter qu'un seul projet.
        #[arg(long)]
        project: Option<String>,
        /// Conserve le dossier source après publication.
        #[arg(long)]
        no_delete: bool,
        /// Restaure les analyses archivées dans `docs/` après la copie.
        #[arg(long)]
        restore_archives: bool,
        /// Liste les projets sans archiver, copier ni supprimer.
        #[arg(long)]
        dry_run: bool,
        /// Active le bypass direct des vidéos du template.
        #[arg(long)]
        direct: bool,
    },
}

pub(crate) fn run(config: &Config, args: Step7Args) -> Result<ExitCode> {
    match args.command {
        Step7Command::Finalize {
            work_dir,
            output_dir,
            archives_dir,
            logs_dir,
            mode,
            project,
            no_delete,
            restore_archives,
            dry_run,
            direct,
        } => {
            let resolved = config.resolved_paths();
            let work_dir = work_dir.unwrap_or(resolved.projects);
            let output_dir = output_dir.unwrap_or(resolved.finalized);
            let archives_dir = archives_dir.unwrap_or(resolved.archives);
            let logs_dir = logs_dir.unwrap_or(resolved.logs);
            let mode_text = mode.unwrap_or_else(|| config.steps.step7.mode.clone());
            let mode = mode_text
                .parse::<FinalizeMode>()
                .map_err(|error| anyhow::anyhow!(error))?;

            let bypass = if direct || config.steps.step8.post.direct {
                template_bypass_with(config, false, true)
            } else {
                workflow_steps::template::Bypass::default()
            };
            if dry_run {
                let projects = find_projects_to_finalize(
                    &work_dir,
                    mode,
                    project.as_deref(),
                    &bypass,
                    &config.steps.step8.post.ffprobe,
                )
                .with_context(|| format!("analyse de {}", work_dir.display()))?;
                let names: Vec<String> = projects
                    .iter()
                    .filter_map(|path| path.file_name())
                    .map(|name| name.to_string_lossy().to_string())
                    .collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "dry_run": true,
                        "work_dir": work_dir,
                        "output_dir": output_dir,
                        "archives_dir": archives_dir,
                        "mode": mode.as_str(),
                        "projects": names,
                    }))?
                );
                return Ok(ExitCode::SUCCESS);
            }

            let options = Step7Options {
                work_dir,
                output_dir,
                archives_dir,
                logs_dir,
                fallback_output_dir: resolved.finalized_fallback,
                mode,
                restore_archives: restore_archives || config.steps.step7.restore_archives,
                delete_source: !no_delete && config.steps.step7.delete_source,
                project_filter: project,
                bypass,
                ffprobe: config.steps.step8.post.ffprobe.clone(),
            };
            let report = finalize_work_dir(&options)
                .with_context(|| format!("finalisation de {}", options.work_dir.display()))?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if !report.failures.is_empty() {
                anyhow::bail!(
                    "{} projet(s) non finalisé(s): {}",
                    report.failures.len(),
                    report.failures.join(", ")
                );
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
