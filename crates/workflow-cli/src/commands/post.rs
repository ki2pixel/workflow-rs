//! Sous-commandes `post` : post-traitement A5/A6/A7.

use anyhow::Result;
use clap::{Args, Subcommand};
use serde_json::json;
use std::path::PathBuf;
use std::process::ExitCode;
use workflow_core::Config;
use workflow_steps::post::{run_post_for_folders_separate, run_post_project, PostOptions};

use super::missions::{folder_for_project, load_missions_for_folders};

#[derive(Debug, Args)]
pub(crate) struct PostArgs {
    #[command(subcommand)]
    command: PostCommand,
}

#[derive(Debug, Subcommand)]
enum PostCommand {
    /// Calcule A5/A6/A7 et publie un `.ecproj` `_assist` par projet brut.
    Run {
        /// Dossier projet contenant `projets/` et `docs/` (répétable).
        #[arg(long = "folder")]
        folders: Vec<PathBuf>,
        /// Projet `.ecproj` brut (répétable ; alternative à --folder).
        #[arg(long = "project")]
        projects: Vec<PathBuf>,
        /// Dossier docs explicite (un seul --project).
        #[arg(long)]
        docs: Option<PathBuf>,
        /// Préfixe du template A6 (répétable ; remplace la liste configurée).
        #[arg(long = "template-prefix")]
        template_prefixes: Vec<String>,
        /// Suffixe du projet assisté (défaut : `_assist`).
        #[arg(long)]
        suffix: Option<String>,
        /// Exécutable ffmpeg (défaut : configuration).
        #[arg(long)]
        ffmpeg: Option<PathBuf>,
        /// Exécutable ffprobe (défaut : configuration).
        #[arg(long)]
        ffprobe: Option<PathBuf>,
        /// Calcule les rapports sans publier le projet `_assist`.
        #[arg(long)]
        report_only: bool,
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

pub(crate) fn run(config: &Config, args: PostArgs) -> Result<ExitCode> {
    match args.command {
        PostCommand::Run {
            folders,
            projects,
            docs,
            template_prefixes,
            suffix,
            ffmpeg,
            ffprobe,
            report_only,
            direct,
            no_email,
            no_mission_overlay,
        } => {
            if folders.is_empty() && projects.is_empty() {
                anyhow::bail!("passer au moins --folder ou --project");
            }
            if docs.is_some() && projects.len() > 1 {
                anyhow::bail!("--docs n'est autorisé qu'avec un seul --project");
            }
            if direct && !projects.is_empty() {
                anyhow::bail!("--direct ne s'applique qu'aux dossiers --folder");
            }
            let mut options = PostOptions::from_config(config, &config.steps.step8.docs_subfolder);
            if !template_prefixes.is_empty() {
                options.template_prefixes = template_prefixes;
            }
            if let Some(suffix) = suffix {
                options.suffix = suffix;
            }
            if let Some(ffmpeg) = ffmpeg {
                options.ffmpeg = ffmpeg;
            }
            if let Some(ffprobe) = ffprobe {
                options.ffprobe = ffprobe;
            }
            options.report_only = report_only;
            if direct {
                options.direct = true;
            }
            if no_mission_overlay {
                options.mission_overlay = false;
            }
            let mut mission_folders = folders.clone();
            mission_folders.extend(projects.iter().map(|project| folder_for_project(project)));
            if !no_email {
                let global_fallback = options.a7_global_fallback;
                options.missions =
                    load_missions_for_folders(config, &mission_folders, global_fallback);
            }
            let mut results = Vec::new();
            let mut failures = 0usize;
            let folder_summaries = run_post_for_folders_separate(&folders, &options);
            for (folder, summary) in folders.iter().zip(folder_summaries) {
                failures += summary.failures.len();
                results.push(json!({
                    "folder": folder.to_string_lossy(),
                    "summary": summary
                }));
            }
            for project in projects {
                let outcome = run_post_project(&options, &project, docs.as_deref());
                if outcome.error.is_some() {
                    failures += 1;
                }
                results.push(json!({
                    "project": project.to_string_lossy(),
                    "outcome": outcome
                }));
            }
            println!("{}", serde_json::to_string_pretty(&results)?);
            if failures > 0 {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
