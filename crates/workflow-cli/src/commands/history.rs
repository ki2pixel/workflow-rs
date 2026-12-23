//! Sous-commande `history` : import, statistiques et audit d'URL SQLite.

use anyhow::Result;
use clap::{Args, Subcommand};
use serde_json::json;
use std::path::PathBuf;
use std::process::ExitCode;
use workflow_core::Config;
use workflow_ingest::history::HistoryRepository;
use workflow_ingest::url::normalize_url;

#[derive(Debug, Args)]
pub(crate) struct HistoryArgs {
    #[command(subcommand)]
    command: HistoryCommand,
}

#[derive(Debug, Subcommand)]
enum HistoryCommand {
    /// Importe une base historique compatible en lecture seule vers la base Rust isolée.
    Import {
        /// Base source (`download_history.sqlite3`).
        #[arg(long)]
        from: PathBuf,
        /// Remplace l'historique Rust au lieu de fusionner.
        #[arg(long)]
        replace: bool,
        /// Compte les lignes sans écrire.
        #[arg(long)]
        dry_run: bool,
    },
    /// Affiche le nombre d'URL et d'échecs dans la base Rust.
    Stats,
    /// Vérifie que les URL stockées sont déjà normalisées (migration).
    Audit {
        /// Nombre d'exemples affichés.
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
}

pub(crate) fn run(config: &Config, args: HistoryArgs) -> Result<ExitCode> {
    let resolved = config.resolved_paths();
    match args.command {
        HistoryCommand::Import {
            from,
            replace,
            dry_run,
        } => {
            if dry_run {
                let source_count = HistoryRepository::preview_import(&from)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "dry_run": true,
                        "source": from,
                        "source_count": source_count,
                        "destination": resolved.history_db,
                    }))?
                );
            } else {
                let repository = HistoryRepository::open(&resolved.history_db)?;
                let report = repository.import_from(&from, replace)?;
                println!("{}", serde_json::to_string_pretty(&report)?);
            }
        }
        HistoryCommand::Stats => {
            let repository = HistoryRepository::open(&resolved.history_db)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "path": repository.path(),
                    "history": repository.count()?,
                    "failures": repository.failure_count()?,
                }))?
            );
        }
        HistoryCommand::Audit { limit } => {
            let repository = HistoryRepository::open(&resolved.history_db)?;
            let entries = repository.get_ts_by_url()?;
            let mut changes = Vec::new();
            for url in entries.keys() {
                let normalized = normalize_url(url);
                if &normalized != url {
                    changes.push(json!({
                        "stored": url,
                        "normalized": normalized,
                    }));
                }
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "path": repository.path(),
                    "total": entries.len(),
                    "changes": changes.len(),
                    "examples": changes.iter().take(limit).collect::<Vec<_>>(),
                }))?
            );
            if !changes.is_empty() {
                anyhow::bail!(
                    "{} URL(s) ne sont pas normalisées: le moniteur risque de les retélécharger",
                    changes.len()
                );
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
