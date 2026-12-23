//! Sous-commande de rétention et garde-fous de chemins destructifs.

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use workflow_core::Config;
use workflow_steps::retention::{apply_retention, plan_retention, RetentionOptions};

#[derive(Debug, Args)]
pub(crate) struct RetentionArgs {
    #[command(subcommand)]
    command: RetentionCommand,
}

#[derive(Debug, Subcommand)]
enum RetentionCommand {
    /// Liste les candidats sans supprimer.
    Plan(RetentionOverrides),
    /// Supprime les candidats retenus (action explicite).
    Apply(RetentionOverrides),
}

#[derive(Debug, Args, Clone)]
struct RetentionOverrides {
    /// Par défaut : `paths.projects`.
    #[arg(long)]
    projects_dir: Option<PathBuf>,
    /// Par défaut : `paths.archives`.
    #[arg(long)]
    archives_dir: Option<PathBuf>,
    /// Par défaut : `paths.logs`.
    #[arg(long)]
    logs_dir: Option<PathBuf>,
    /// Par défaut : `paths.downloads`.
    #[arg(long)]
    downloads_dir: Option<PathBuf>,
    /// Seuil d'inactivité des projets sources, en heures (0 désactive).
    #[arg(long)]
    orphan_hours: Option<f64>,
    /// Rétention des archives d'analyses, en jours (0 désactive).
    #[arg(long)]
    archives_days: Option<u64>,
    /// Rétention des journaux, en jours (0 désactive).
    #[arg(long)]
    logs_days: Option<u64>,
    /// Rétention des téléchargements, en jours (0 désactive).
    #[arg(long)]
    downloads_days: Option<u64>,
    /// Rétention des rapports JSON, en jours (0 désactive).
    #[arg(long)]
    reports_days: Option<u64>,
}

pub(crate) fn run(config: &Config, args: RetentionArgs) -> Result<ExitCode> {
    match args.command {
        RetentionCommand::Plan(overrides) => {
            let options = retention_options(config, overrides, true);
            validate_retention_paths(&options, config)?;
            let report = plan_retention(&options).context("calcul du plan de rétention")?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        RetentionCommand::Apply(overrides) => {
            let options = retention_options(config, overrides, false);
            validate_retention_paths(&options, config)?;
            let report = apply_retention(&options).context("application de la rétention")?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if !report.errors.is_empty() {
                anyhow::bail!("{} suppression(s) en échec", report.errors.len());
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn retention_options(
    config: &Config,
    overrides: RetentionOverrides,
    dry_run: bool,
) -> RetentionOptions {
    let resolved = config.resolved_paths();
    let downloads_dir = overrides.downloads_dir.unwrap_or(resolved.downloads);
    let downloads_managed =
        normalized_path(&downloads_dir).starts_with(normalized_path(&resolved.base));
    RetentionOptions {
        projects_dir: overrides.projects_dir.unwrap_or(resolved.projects),
        archives_dir: overrides.archives_dir.unwrap_or(resolved.archives),
        logs_dir: overrides.logs_dir.unwrap_or(resolved.logs),
        downloads_dir,
        downloads_managed,
        orphan_hours: overrides
            .orphan_hours
            .unwrap_or(config.steps.step7.cleanup_threshold_hours),
        archives_days: overrides
            .archives_days
            .unwrap_or(config.retention.archives_days),
        logs_days: overrides.logs_days.unwrap_or(config.retention.logs_days),
        downloads_days: overrides
            .downloads_days
            .unwrap_or(config.retention.downloads_days),
        reports_days: overrides
            .reports_days
            .unwrap_or(config.retention.reports_days),
        dry_run,
    }
}

/// Normalise un chemin sans dépendre de l'existence de la destination.
///
/// Le plus long ancêtre existant est canonicalisé (liens symboliques et
/// montages compris), puis le suffixe restant est normalisé lexicalement
/// (`..` et `.` ne peuvent donc pas contourner les garde-fous).
fn normalized_path(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    for ancestor in absolute.ancestors() {
        if let Ok(canonical) = std::fs::canonicalize(ancestor) {
            let remainder = absolute.strip_prefix(ancestor).unwrap_or(Path::new(""));
            return lexical_normalize(&canonical.join(remainder));
        }
    }
    lexical_normalize(&absolute)
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if normalized.file_name().is_some() {
                    normalized.pop();
                } else if !normalized.has_root() {
                    normalized.push(component.as_os_str());
                }
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
        }
    }
    normalized
}

fn validate_retention_paths(options: &RetentionOptions, config: &Config) -> Result<()> {
    let resolved = config.resolved_paths();
    let cwd = std::env::current_dir().context("répertoire courant introuvable")?;
    let mut protected = vec![
        normalized_path(&resolved.base),
        normalized_path(&resolved.finalized),
        normalized_path(&resolved.cache_root),
        normalized_path(&cwd),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        protected.push(normalized_path(Path::new(&home)));
    }
    let deliverables = [
        normalized_path(&resolved.finalized),
        normalized_path(&resolved.cache_root),
    ];
    let roots = [
        ("projets", &options.projects_dir),
        ("archives", &options.archives_dir),
        ("journaux", &options.logs_dir),
        ("téléchargements", &options.downloads_dir),
    ];
    for (label, root) in roots {
        let root = normalized_path(root);
        if root == Path::new("/")
            || protected.iter().any(|guard| guard.starts_with(&root))
            || deliverables.iter().any(|guard| root.starts_with(guard))
        {
            anyhow::bail!(
                "rétention refusée pour les {label}: {} est un répertoire racine, un parent du runtime ou un livrable",
                root.display()
            );
        }
    }
    if options.downloads_days > 0 && !options.downloads_managed {
        anyhow::bail!(
            "nettoyage des téléchargements refusé: {} est hors du runtime ; utilisez 0 ou un répertoire dédié sous paths.base",
            options.downloads_dir.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn safe_config(root: &Path) -> Config {
        let mut config = Config::default();
        config.paths.base = root.join("runtime");
        config.paths.finalized = root.join("runtime/finalized");
        config.paths.cache_root = root.join("runtime/cache");
        config.paths.projects = Some(root.join("runtime/projets_extraits"));
        config.paths.archives = Some(root.join("runtime/archives"));
        config.paths.logs = Some(root.join("runtime/logs"));
        config.paths.downloads = Some(root.join("runtime/downloads"));
        config
    }

    fn safe_options(root: &Path) -> RetentionOptions {
        RetentionOptions {
            projects_dir: root.join("runtime/projets_extraits"),
            archives_dir: root.join("runtime/archives"),
            logs_dir: root.join("runtime/logs"),
            downloads_dir: root.join("runtime/downloads"),
            downloads_managed: true,
            orphan_hours: 48.0,
            archives_days: 30,
            logs_days: 30,
            downloads_days: 7,
            reports_days: 30,
            dry_run: true,
        }
    }

    #[test]
    fn normalized_path_resolves_nonexistent_traversal_lexically() {
        let dir = tempfile::tempdir().unwrap();
        let canonical_root = std::fs::canonicalize(dir.path()).unwrap();
        let target = dir.path().join("missing/../ok/./file");
        assert_eq!(normalized_path(&target), canonical_root.join("ok/file"));
    }

    #[test]
    fn validate_retention_paths_rejects_roots_parents_and_deliverables() {
        let dir = tempfile::tempdir().unwrap();
        let config = safe_config(dir.path());
        let options = safe_options(dir.path());
        assert!(validate_retention_paths(&options, &config).is_ok());

        let mut root_options = options.clone();
        root_options.projects_dir = PathBuf::from("/");
        assert!(validate_retention_paths(&root_options, &config).is_err());

        let mut parent = options.clone();
        parent.projects_dir = dir.path().to_path_buf();
        assert!(validate_retention_paths(&parent, &config).is_err());

        let mut deliverable = options.clone();
        deliverable.logs_dir = dir.path().join("runtime/finalized/logs");
        assert!(validate_retention_paths(&deliverable, &config).is_err());

        let mut traversal = options.clone();
        traversal.archives_dir = dir.path().join("runtime/projets/../../..");
        assert!(validate_retention_paths(&traversal, &config).is_err());
    }

    #[test]
    fn retention_options_marks_downloads_outside_runtime_as_unmanaged() {
        let dir = tempfile::tempdir().unwrap();
        let config = safe_config(dir.path());
        let inside = retention_options(
            &config,
            RetentionOverrides {
                projects_dir: None,
                archives_dir: None,
                logs_dir: None,
                downloads_dir: None,
                orphan_hours: None,
                archives_days: None,
                logs_days: None,
                downloads_days: None,
                reports_days: None,
            },
            true,
        );
        assert!(inside.downloads_managed);
        let outside = retention_options(
            &config,
            RetentionOverrides {
                projects_dir: None,
                archives_dir: None,
                logs_dir: None,
                downloads_dir: Some(dir.path().join("external")),
                orphan_hours: None,
                archives_days: None,
                logs_days: None,
                downloads_days: Some(7),
                reports_days: None,
            },
            true,
        );
        assert!(!outside.downloads_managed);
        assert!(validate_retention_paths(&outside, &config).is_err());
        let mut disabled = outside;
        disabled.downloads_days = 0;
        assert!(validate_retention_paths(&disabled, &config).is_ok());
    }
}
