//! Définitions Clap communes à la CLI `workflow-cli`.

use clap::{Parser, Subcommand};
use std::path::PathBuf;

use crate::commands;

#[derive(Debug, Parser)]
#[command(name = "workflow-cli", version, about = "CLI du pipeline Rust")]
pub(crate) struct Cli {
    /// Fichier TOML. Les secrets sont surchargés par l'environnement.
    #[arg(long, global = true, default_value = "config/config.toml")]
    pub(crate) config: PathBuf,

    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Vérifie ou affiche la configuration.
    Config(commands::config::ConfigArgs),
    /// Historique SQLite des téléchargements (import, stats, audit).
    History(commands::history::HistoryArgs),
    /// Diagnostic du webhook, sans écriture d'historique.
    Webhook(commands::webhook::WebhookArgs),
    /// Missions client extraites des emails de recadrage (cache SQLite).
    Email(commands::email::EmailArgs),
    /// Télécharge une URL avec le même moteur que le moniteur (sans historique).
    Download(commands::download::DownloadArgs),
    /// Extraction des archives et normalisation vidéo STEP1.
    Step1(commands::step1::Step1Args),
    /// Détection de scènes STEP2 (TransNetV2 ONNX Runtime).
    Step2(commands::step2::Step2Args),
    /// Diarisation audio STEP3 (YAMNet Split Coral, ECAPA-TDNN, AHC).
    #[cfg(unix)]
    Step3(commands::step3::Step3Args),
    /// Tracking facial et objets STEP4 (BlazeFace, FaceMesh, Coral).
    #[cfg(unix)]
    Step4(commands::step4::Step4Args),
    /// Sous-commandes de STEP5 (réduction JSON).
    Step5(commands::step5::Step5Args),
    /// Sous-commandes de STEP6 (pré-traitement AE).
    Step6(commands::step6::Step6Args),
    /// Finalisation STEP7 et archivage des analyses.
    Step7(commands::step7::Step7Args),
    /// Génération des projets EffectCraft (STEP8, effectcraft-cli headless).
    Step8(commands::step8::Step8Args),
    /// Post-traitement A5/A6/A7 d'un projet ou d'un dossier (second `.ecproj`).
    Post(commands::post::PostArgs),
    /// Contrôle qualité read-only après export humain (`qa.json`).
    Qa(commands::qa::QaArgs),
    /// Planifie ou applique la rétention des données de travail.
    Retention(commands::retention::RetentionArgs),
}
