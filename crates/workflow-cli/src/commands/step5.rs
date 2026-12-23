//! Sous-commandes `step5` : réduction JSON audio et vidéo.

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;
use workflow_core::Config;
use workflow_steps::step5::audio::{read_audio_meta, reduce_audio_file};
use workflow_steps::step5::batch::{run_step5_batch, Step5BatchOptions};
use workflow_steps::step5::video::{reduce_video_file, VideoOptions};

use super::missions::template_bypass;

#[derive(Debug, Args)]
pub(crate) struct Step5Args {
    #[command(subcommand)]
    command: Step5Command,
}

#[derive(Debug, Subcommand)]
enum Step5Command {
    /// Réduit tous les projets d'un répertoire (mode orchestrateur).
    Project {
        /// Dossier contenant les projets (`projets_extraits`).
        #[arg(long)]
        work_dir: PathBuf,
        /// Filtre les dossiers projet par mot-clé (vide = tous).
        #[arg(long)]
        keyword: Option<String>,
    },
    /// Réduit un fichier `_audio.json` (ou un audio brut STEP3).
    Audio {
        #[arg(long)]
        input: PathBuf,
        /// Par défaut, réécrit le fichier d'entrée de façon atomique.
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Réduit un fichier de tracking STEP4 (ou un tracking déjà réduit).
    Video {
        #[arg(long)]
        input: PathBuf,
        /// Par défaut : `<stem>_tracking.json` (ou réécriture si le nom le contient déjà).
        #[arg(long)]
        output: Option<PathBuf>,
        /// Audio réduit ou brut, utilisé pour `temporal_alignment`.
        #[arg(long)]
        audio: Option<PathBuf>,
        #[arg(long)]
        no_tracking_analytics: bool,
        #[arg(long)]
        expression_summary: bool,
        /// Clés séparées par des virgules, par exemple `jawOpen,eyeBlinkLeft`.
        #[arg(long, value_delimiter = ',')]
        expression_keys: Option<Vec<String>>,
    },
}

pub(crate) fn default_video_output(input: &std::path::Path) -> PathBuf {
    let name = input
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    if name.to_ascii_lowercase().ends_with("_tracking.json") {
        return input.to_path_buf();
    }
    let stem = input
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("tracking");
    input.with_file_name(format!("{stem}_tracking.json"))
}

pub(crate) fn run(config: &Config, args: Step5Args) -> Result<ExitCode> {
    match args.command {
        Step5Command::Project { work_dir, keyword } => {
            let report = run_step5_batch(&Step5BatchOptions {
                work_dir,
                keyword: keyword.unwrap_or_else(|| config.steps.filter.keyword.clone()),
                docs_subfolder: config.steps.filter.docs_subfolder.clone(),
                tracking_analytics: config.steps.step5.tracking_analytics,
                expression_summary: config.steps.step5.expression_summary,
                expression_keys: config.steps.step5.expression_keys.clone(),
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
                anyhow::bail!("STEP5: {} fichier(s) en échec", report.failures.len());
            }
        }
        Step5Command::Audio { input, output } => {
            let output = output.unwrap_or_else(|| input.clone());
            let meta = reduce_audio_file(&input, &output)
                .with_context(|| format!("réduction audio de {}", input.display()))?;
            println!("{}", serde_json::to_string(&meta)?);
        }
        Step5Command::Video {
            input,
            output,
            audio,
            no_tracking_analytics,
            expression_summary,
            expression_keys,
        } => {
            let output = output.unwrap_or_else(|| default_video_output(&input));
            let audio = match audio {
                Some(path) => Some(read_audio_meta(&path).with_context(|| {
                    format!("lecture des métadonnées audio {}", path.display())
                })?),
                None => None,
            };
            let options = VideoOptions {
                tracking_analytics: config.steps.step5.tracking_analytics && !no_tracking_analytics,
                expression_summary: config.steps.step5.expression_summary || expression_summary,
                expression_keys: expression_keys
                    .unwrap_or_else(|| config.steps.step5.expression_keys.clone()),
                audio,
            };
            let meta = reduce_video_file(&input, &output, &options)
                .with_context(|| format!("réduction vidéo de {}", input.display()))?;
            println!("{}", serde_json::to_string(&meta)?);
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::default_video_output;
    use std::path::PathBuf;

    #[test]
    fn given_uppercase_tracking_suffix_when_default_video_output_then_unchanged() {
        for name in ["VIDEO_TRACKING.JSON", "video_tracking.json"] {
            let input = PathBuf::from("/tmp").join(name);
            assert_eq!(default_video_output(&input), input);
        }
    }

    #[test]
    fn given_video_when_default_video_output_then_tracking_suffix_is_added() {
        let input = PathBuf::from("/tmp/clip.mp4");
        assert_eq!(
            default_video_output(&input),
            PathBuf::from("/tmp/clip_tracking.json")
        );
    }
}
