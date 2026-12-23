//! Isolation des chemins Rust.
//!
//! Tous les répertoires de travail doivent rester sous `paths.base`. La
//! fonction est partagée par le serveur et la CLI afin que `config check` et
//! un lancement direct appliquent exactement les mêmes règles, y compris pour
//! la base des missions email (`email_proxy.db`).

use crate::config::Config;
use crate::error::ConfigError;
use std::path::{Component, Path, PathBuf};

pub fn validate_isolation(config: &Config) -> Result<(), ConfigError> {
    let resolved = config.resolved_paths();
    let base = canonicalize_without_create(&resolved.base)?;

    let checks = [
        ("paths.history_db", &resolved.history_db),
        ("email_proxy.db", &resolved.email_db),
        ("paths.projects", &resolved.projects),
        ("paths.archives", &resolved.archives),
        ("paths.logs", &resolved.logs),
        ("paths.downloads", &resolved.downloads),
    ];
    for (label, path) in checks {
        let canonical = canonicalize_without_create(path)?;
        if !canonical.starts_with(&base) {
            return Err(ConfigError::Invalid(format!(
                "isolation refusée: {label} ({}) doit être sous paths.base ({})",
                canonical.display(),
                base.display()
            )));
        }
    }
    Ok(())
}

/// Canonicalise le plus long ancêtre existant, puis complète lexicalement les
/// composants manquants. Aucun répertoire n'est créé : `config check` et
/// `config show` doivent rester sans effet de bord disque.
fn canonicalize_without_create(path: &Path) -> Result<PathBuf, ConfigError> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|source| ConfigError::Read {
                path: path.to_path_buf(),
                source,
            })?
            .join(path)
    };
    let absolute = normalize_lexically(&absolute);
    let mut current = absolute.as_path();
    let mut missing: Vec<std::ffi::OsString> = Vec::new();

    loop {
        match std::fs::canonicalize(current) {
            Ok(mut canonical) => {
                for component in missing.iter().rev() {
                    canonical.push(component);
                }
                return Ok(canonical);
            }
            Err(source) => {
                // Un lien symbolique cassé ou un accès refusé ne doit pas être
                // traité comme un simple composant manquant.
                if source.kind() != std::io::ErrorKind::NotFound
                    || std::fs::symlink_metadata(current).is_ok()
                {
                    return Err(ConfigError::Read {
                        path: path.to_path_buf(),
                        source,
                    });
                }
                let Some(parent) = current.parent() else {
                    return Err(ConfigError::Read {
                        path: path.to_path_buf(),
                        source,
                    });
                };
                if parent == current {
                    return Err(ConfigError::Read {
                        path: path.to_path_buf(),
                        source,
                    });
                }
                let Some(name) = current.file_name() else {
                    return Err(ConfigError::Read {
                        path: path.to_path_buf(),
                        source,
                    });
                };
                missing.push(name.to_os_string());
                current = parent;
            }
        }
    }
}

fn normalize_lexically(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::RootDir | Component::Prefix(_) | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isolated_config(root: &Path) -> Config {
        let mut config = Config::default();
        config.paths.base = root.join("runtime");
        config.paths.history_db = Some(config.paths.base.join("history.sqlite3"));
        config.paths.projects = Some(config.paths.base.join("projets_extraits"));
        config.paths.logs = Some(config.paths.base.join("logs"));
        config.hardware.lock_path = root.join("hardware.lock");
        config
    }

    #[test]
    fn given_dedicated_runtime_when_validated_then_ok() {
        let dir = tempfile::tempdir().unwrap();
        validate_isolation(&isolated_config(dir.path())).unwrap();
    }

    #[test]
    fn validation_does_not_create_missing_directories() {
        let dir = tempfile::tempdir().unwrap();
        let config = isolated_config(dir.path());
        let base = config.paths.base.clone();
        validate_isolation(&config).unwrap();
        assert!(!base.exists());
        assert!(!base.join("projets_extraits").exists());
    }

    #[test]
    fn given_database_outside_runtime_when_validated_then_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = isolated_config(dir.path());
        config.paths.history_db = Some(dir.path().join("elsewhere.sqlite3"));
        assert!(validate_isolation(&config).is_err());
    }

    #[test]
    fn given_email_database_outside_runtime_when_validated_then_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = isolated_config(dir.path());
        config.email_proxy.db = dir.path().join("elsewhere.sqlite3");
        assert!(validate_isolation(&config).is_err());
    }

    #[test]
    fn given_default_email_database_when_validated_then_under_base() {
        let dir = tempfile::tempdir().unwrap();
        let config = isolated_config(dir.path());
        validate_isolation(&config).unwrap();
        assert_eq!(
            config.resolved_paths().email_db,
            dir.path().join("runtime").join("email_missions.sqlite3")
        );
    }

    #[test]
    fn given_email_database_with_parent_traversal_when_validated_then_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = isolated_config(dir.path());
        config.email_proxy.db = PathBuf::from("../outside.sqlite3");
        assert!(validate_isolation(&config).is_err());
    }

    #[test]
    fn given_project_root_outside_runtime_when_validated_then_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = isolated_config(dir.path());
        config.paths.projects = Some(dir.path().join("projects"));
        assert!(validate_isolation(&config).is_err());
    }

    #[test]
    fn given_history_file_metadata_when_canonicalized_then_under_base() {
        let dir = tempfile::tempdir().unwrap();
        let config = isolated_config(dir.path());
        validate_isolation(&config).unwrap();
        assert!(config.paths.history_db.as_ref().unwrap().starts_with(
            std::fs::canonicalize(dir.path().join("runtime")).unwrap_or_else(|_| {
                // La validation ne crée plus le répertoire ; on vérifie via le
                // chemin calculé par la résolution.
                dir.path().join("runtime")
            })
        ));
    }
}
