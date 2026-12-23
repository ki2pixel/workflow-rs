//! Sous-commande `webhook` : sonde réseau en lecture seule.

use anyhow::Result;
use clap::{Args, Subcommand};
use serde_json::json;
use std::process::ExitCode;
use workflow_core::Config;
use workflow_ingest::history::HistoryRepository;
use workflow_ingest::monitor::{plan_downloads, PlanContext};
use workflow_ingest::webhook::WebhookClient;

use super::block_on_cli;

#[derive(Debug, Args)]
pub(crate) struct WebhookArgs {
    #[command(subcommand)]
    command: WebhookCommand,
}

#[derive(Debug, Subcommand)]
enum WebhookCommand {
    /// Interroge le webhook une fois et affiche le nombre d'enregistrements.
    Probe {
        /// Sortie JSON complète.
        #[arg(long)]
        json: bool,
        /// Compare le webhook à l'historique Rust et liste ce qui serait téléchargé.
        #[arg(long)]
        plan: bool,
    },
}

pub(crate) fn run(config: &Config, args: WebhookArgs) -> Result<ExitCode> {
    match args.command {
        WebhookCommand::Probe {
            json: as_json,
            plan,
        } => {
            let client = WebhookClient::new(&config.webhook)?;
            let records = block_on_cli(client.fetch())?;
            let status = client.status();
            let Some(records) = records else {
                anyhow::bail!(
                    "webhook indisponible: {}",
                    status.error.unwrap_or_else(|| "erreur inconnue".into())
                );
            };
            if plan {
                let resolved = config.resolved_paths();
                let repository = HistoryRepository::open(&resolved.history_db)?;
                let history = repository.get_urls()?;
                let failures = repository.get_failure_map()?;
                let tracked = std::collections::HashSet::new();
                let plans = plan_downloads(
                    &records,
                    &PlanContext {
                        history: &history,
                        failures: &failures,
                        tracked: &tracked,
                        now: chrono::Utc::now(),
                        interval_s: config.webhook.interval_s,
                        cooldown_max_s: config.download.cooldown_max_s,
                    },
                );
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "history": history.len(),
                        "failures": failures.len(),
                        "records": records.len(),
                        "planned": plans.len(),
                        "plans": plans,
                    }))?
                );
                return Ok(ExitCode::SUCCESS);
            }
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "status": status,
                        "count": records.len(),
                        "records": records.iter().take(10).collect::<Vec<_>>(),
                    }))?
                );
            } else {
                println!(
                    "webhook: {} enregistrement(s), disponible={}, dernier échange={}",
                    records.len(),
                    status.available,
                    status.last_fetch_ts.unwrap_or_else(|| "n/a".into())
                );
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
