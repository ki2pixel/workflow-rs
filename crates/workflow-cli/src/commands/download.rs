//! Sous-commande `download` : téléchargement isolé sans historique.

use anyhow::Result;
use clap::Args;
use std::path::PathBuf;
use std::process::ExitCode;
use workflow_core::Config;
use workflow_ingest::download::Downloader;

use super::block_on_cli;

#[derive(Debug, Args)]
pub(crate) struct DownloadArgs {
    #[arg(long)]
    url: String,
    /// Timestamp utilisé pour le nom de repli et le journal.
    #[arg(long)]
    timestamp: Option<String>,
    /// Répertoire de destination, explicite pour ne pas polluer STEP1.
    #[arg(long)]
    output_dir: PathBuf,
    #[arg(long)]
    filename: Option<String>,
}

pub(crate) fn run(config: &Config, args: DownloadArgs) -> Result<ExitCode> {
    let output_dir = args.output_dir;
    std::fs::create_dir_all(&output_dir)?;
    let timestamp = args
        .timestamp
        .unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string());
    let downloader = Downloader::new(&config.download)?;
    let result = block_on_cli(downloader.download(
        &args.url,
        &timestamp,
        &output_dir,
        args.filename.as_deref(),
        None,
    ))?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    if !result.success {
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}
