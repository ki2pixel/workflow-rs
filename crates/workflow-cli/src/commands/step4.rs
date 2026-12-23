//! Sous-commande `step4` : tracking facial et objets.

use anyhow::Result;
use clap::{Args, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;
use workflow_core::Config;
use workflow_steps::step4::{run_step4, Step4Options};

use super::missions::template_bypass;

#[derive(Debug, Args)]
pub(crate) struct Step4Args {
    #[command(subcommand)]
    command: Step4Command,
}

#[derive(Debug, Subcommand)]
enum Step4Command {
    /// Analyse les vidéos d'un dossier et écrit un JSON à côté de chacune.
    Track {
        /// Dossier contenant les vidéos.
        #[arg(long)]
        input_dir: PathBuf,
        /// `tpu` (nominal) ou `cpu` (tests/dépannage).
        #[arg(long)]
        device: Option<String>,
        /// Désactive EfficientDet et ne conserve que les visages.
        #[arg(long)]
        no_object_detection: bool,
        /// Nombre de frames sans visage avant d'activer les objets.
        #[arg(long)]
        object_min_missing: Option<u32>,
        /// Nombre de frames consécutives avec visage avant réinitialisation.
        #[arg(long)]
        face_reset_frames: Option<u32>,
        /// Force une largeur de décodage (0 = résolution source).
        #[arg(long)]
        decode_width: Option<u32>,
        /// Force une hauteur de décodage (0 = résolution source).
        #[arg(long)]
        decode_height: Option<u32>,
        /// Remplace le répertoire des journaux STEP4.
        #[arg(long)]
        logs_dir: Option<PathBuf>,
        /// Surcharge la bibliothèque TFLite C.
        #[arg(long)]
        tflite: Option<PathBuf>,
        /// Surcharge la bibliothèque Edge TPU.
        #[arg(long)]
        edgetpu: Option<PathBuf>,
        /// Autorise un JSON partiel si le CSV ou l'audio manquent (tests).
        #[arg(long)]
        allow_partial_speaking: bool,
    },
}

pub(crate) fn run(config: &Config, args: Step4Args) -> Result<ExitCode> {
    match args.command {
        Step4Command::Track {
            input_dir,
            device,
            no_object_detection,
            object_min_missing,
            face_reset_frames,
            decode_width,
            decode_height,
            logs_dir,
            tflite,
            edgetpu,
            allow_partial_speaking,
        } => {
            let mut options = Step4Options::from_config(config, input_dir)?;
            options.bypass = template_bypass(config, false);
            options.allow_partial_speaking = allow_partial_speaking;
            if let Some(path) = tflite {
                options.models.tflite = path;
            }
            if let Some(path) = edgetpu {
                options.models.edgetpu = path;
            }
            if let Some(device) = device {
                let device = workflow_steps::step4::engine::ExecutionDevice::parse(&device)?;
                options.set_device(config, device);
            }
            if no_object_detection {
                options.object_detection = false;
                options.models.object_detector = None;
            }
            if let Some(value) = object_min_missing {
                options.object_min_missing = value;
            }
            if let Some(value) = face_reset_frames {
                options.face_reset_frames = value;
            }
            if let Some(value) = decode_width {
                options.decode_width = value;
            }
            if let Some(value) = decode_height {
                options.decode_height = value;
            }
            if let Some(dir) = logs_dir {
                options.logs_dir = Some(dir);
            }
            let report = run_step4(&options)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if !report.success() {
                anyhow::bail!("STEP4: {} vidéo(s) en échec", report.failures.len());
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
