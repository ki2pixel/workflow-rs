//! Sous-commande `qa` : contrôle qualité read-only après export humain.

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use serde_json::json;
use std::path::PathBuf;
use std::process::ExitCode;
use workflow_core::Config;
use workflow_steps::qa::{run_folder, run_qa, QaOptions, QaStatus};

#[derive(Debug, Args)]
pub(crate) struct QaArgs {
    #[command(subcommand)]
    command: QaCommand,
}

#[derive(Debug, Subcommand)]
enum QaCommand {
    /// Contrôle QA d'un export final (ou d'un dossier avec `--folder`) et
    /// écrit `qa.json` sous `--out`.
    Run {
        /// Export final `.mp4` (obligatoire sans `--folder`).
        #[arg(long, required_unless_present = "folder", conflicts_with = "folder")]
        video: Option<PathBuf>,
        /// Dossier d'exports `.mp4` à contrôler en lot. Chaque export reçoit
        /// `<out>/<slug>/qa.json` et le lot écrit `<out>/summary.json`.
        #[arg(long, conflicts_with = "video")]
        folder: Option<PathBuf>,
        /// Projet `.ecproj` brut, optionnel. Sans projet, les contrôles
        /// structurels sont marqués `not_applicable`.
        #[arg(long, conflicts_with = "folder")]
        project: Option<PathBuf>,
        /// Dossier docs, réservé aux contrôles futurs (non utilisé en v1).
        #[arg(long, conflicts_with = "folder")]
        docs: Option<PathBuf>,
        /// Répertoire de sortie explicite : `qa.json` y est écrit, ou la
        /// racine du lot avec `--folder`.
        #[arg(long)]
        out: PathBuf,
        /// Exécutable ffmpeg (défaut : configuration STEP8/post).
        #[arg(long)]
        ffmpeg: Option<PathBuf>,
        /// Exécutable ffprobe (défaut : configuration STEP8/post).
        #[arg(long)]
        ffprobe: Option<PathBuf>,
        /// Répertoire des modèles QA (`face_detection_yunet_2023mar.onnx`).
        #[arg(long)]
        models: Option<PathBuf>,
        /// Bibliothèque ONNX Runtime explicite.
        #[arg(long)]
        onnxruntime: Option<PathBuf>,
        /// Threads intra-op ONNX par session (défaut : runtime, ou calculé
        /// par worker en mode `--folder`).
        #[arg(long)]
        intra_threads: Option<usize>,
        /// Désactive le contrôle OCR des sous-titres.
        #[arg(long)]
        no_ocr: bool,
        /// Désactive le contrôle visage YuNet.
        #[arg(long)]
        no_face: bool,
        /// Active l'annotation du logo source (registre spatial D-052).
        /// Check `pass`/`info`, aucune décision.
        #[arg(long)]
        source_logo: bool,
        /// Active la confirmation visuelle locale (NCC/contours, stabilité
        /// temporelle des zones génériques). Nécessite `--source-logo`.
        #[arg(long, requires = "source_logo")]
        source_logo_visual: bool,
        /// Catalogue TOML du registre des logos source
        /// (défaut : `<models>/qa/source_logos.toml`).
        #[arg(long, requires = "source_logo")]
        source_logo_catalog: Option<PathBuf>,
        /// Racine externe des crops RGBA de référence. Implique
        /// `--source-logo-visual`.
        #[arg(long, requires = "source_logo")]
        source_logo_references: Option<PathBuf>,
        /// Désactive le contrôle logos de la bande haute.
        #[arg(long)]
        no_logo: bool,
        /// Désactive le vérificateur visuel DINOv2 des candidats logos
        /// (`dinov2_vits14_quantized.onnx` + `dinov2_logo_probe.json`),
        /// actif par défaut.
        #[arg(long)]
        no_logo_visual: bool,
        /// Ancien flag opt-in conservé pour compatibilité ; DINOv2 est
        /// désormais actif par défaut.
        #[arg(long, hide = true, conflicts_with = "no_logo_visual")]
        logo_visual: bool,
        /// N'écrit pas les frames de preuve WebP.
        #[arg(long)]
        no_evidence: bool,
        /// Échantillons par segment : 1 (milieu) ou 3 (10/50/90 %).
        #[arg(long, default_value_t = 1)]
        per_segment: usize,
        /// Identifiant vidéo (défaut : nom de fichier sans extension).
        #[arg(long, conflicts_with = "folder")]
        video_id: Option<String>,
        /// Identifiant dossier (ex. `300`).
        #[arg(long, conflicts_with = "folder")]
        folder_id: Option<String>,
        /// Split (`dev`, `holdout`, `reserve`).
        #[arg(long)]
        split: Option<String>,
        /// Nombre de workers du mode `--folder`.
        #[arg(long, default_value_t = 4, requires = "folder")]
        workers: usize,
        /// Limite le nombre d'exports traités en mode `--folder`.
        #[arg(long, requires = "folder")]
        limit: Option<usize>,
        /// Désactive la réutilisation des `qa.json` en mode `--folder`.
        #[arg(long, requires = "folder")]
        no_cache: bool,
    },
}

pub(crate) fn run(config: &Config, args: QaArgs) -> Result<ExitCode> {
    match args.command {
        QaCommand::Run {
            video,
            folder,
            project,
            docs: _,
            out,
            ffmpeg,
            ffprobe,
            models,
            onnxruntime,
            intra_threads,
            no_ocr,
            no_logo,
            no_logo_visual,
            logo_visual,
            no_face,
            source_logo,
            source_logo_visual,
            source_logo_catalog,
            source_logo_references,
            no_evidence,
            per_segment,
            video_id,
            folder_id,
            split,
            workers,
            limit,
            no_cache,
        } => {
            if !matches!(per_segment, 1 | 3) {
                anyhow::bail!("--per-segment doit valoir 1 ou 3");
            }
            let source_logo_visual = source_logo_visual || source_logo_references.is_some();
            let options = QaOptions {
                ffmpeg: ffmpeg.unwrap_or_else(|| config.steps.step8.post.ffmpeg.clone()),
                ffprobe: ffprobe.unwrap_or_else(|| config.steps.step8.post.ffprobe.clone()),
                template_prefixes: config.steps.step8.post.template_prefixes.clone(),
                out_dir: out,
                models_dir: models,
                onnxruntime,
                intra_threads,
                ocr_enabled: !no_ocr,
                logo_enabled: !no_logo,
                logo_visual_enabled: !no_logo_visual || logo_visual,
                face_enabled: !no_face,
                source_logo_enabled: source_logo,
                source_logo_visual,
                source_logo_catalog,
                source_logo_references,
                // Le sidecar de mission est découvert automatiquement à
                // côté du projet ou de l'export.
                mission_sidecar: None,
                evidence_enabled: !no_evidence,
                per_segment,
                video_id,
                folder_id,
                split,
            };
            if let Some(folder) = folder {
                let outcome = run_folder(&folder, &options, workers, limit, !no_cache)
                    .context("exécution du QA par lot")?;
                let payload = json!({
                    "summary_path": outcome.summary_path.to_string_lossy(),
                    "summary": outcome.summary,
                });
                println!("{}", serde_json::to_string_pretty(&payload)?);
                if outcome.summary.has_failures() {
                    return Ok(ExitCode::FAILURE);
                }
            } else {
                let video = video.context("--video ou --folder requis")?;
                let outcome =
                    run_qa(&video, project.as_deref(), &options).context("exécution de QA")?;
                let payload = json!({
                    "qa_path": outcome.qa_path.to_string_lossy(),
                    "report": outcome.report,
                });
                println!("{}", serde_json::to_string_pretty(&payload)?);
                if outcome.report.overall_status == QaStatus::Fail {
                    return Ok(ExitCode::FAILURE);
                }
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
