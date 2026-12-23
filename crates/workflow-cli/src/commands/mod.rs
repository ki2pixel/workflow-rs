//! Implémentations des sous-commandes de `workflow-cli`.
//!
//! Chaque module porte ses arguments Clap et sa logique métier ; `main.rs` se
//! limite au chargement de la configuration et à la répartition des commandes.

use anyhow::{Context, Result};

pub(crate) mod config;
pub(crate) mod download;
pub(crate) mod email;
pub(crate) mod history;
pub(crate) mod missions;
pub(crate) mod post;
pub(crate) mod qa;
pub(crate) mod retention;
pub(crate) mod step1;
pub(crate) mod step2;
#[cfg(unix)]
pub(crate) mod step3;
#[cfg(unix)]
pub(crate) mod step4;
pub(crate) mod step5;
pub(crate) mod step6;
pub(crate) mod step7;
pub(crate) mod step8;
pub(crate) mod webhook;

/// Construit un runtime Tokio `current_thread` pour les commandes CLI.
pub(crate) fn cli_runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("création du runtime Tokio CLI impossible")
}

/// Exécute une future sur un runtime Tokio `current_thread`.
///
/// Les sous-commandes ponctuelles du CLI (webhook, email, téléchargement) sont
/// séquentielles : un pool multi-thread complet est inutile et coûteux à
/// instancier à chaque appel.
pub(crate) fn block_on_cli<F>(future: F) -> Result<F::Output>
where
    F: std::future::Future,
{
    Ok(cli_runtime()?.block_on(future))
}

/// Variante pour les appels réseau qui renvoient déjà un `Result` typé.
pub(crate) fn block_on_cli_result<T, E, F>(future: F) -> Result<T>
where
    F: std::future::Future<Output = std::result::Result<T, E>>,
    E: Into<anyhow::Error>,
{
    block_on_cli(future)?.map_err(Into::into)
}
