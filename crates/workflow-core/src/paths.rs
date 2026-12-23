use crate::config::PathsConfig;
use std::path::{Path, PathBuf};

/// Chemins résolus après application des valeurs par défaut relatives à `base`.
#[derive(Debug, Clone)]
pub struct ResolvedPaths {
    pub base: PathBuf,
    pub models: PathBuf,
    pub mission_overlays: Option<PathBuf>,
    pub projects: PathBuf,
    pub archives: PathBuf,
    pub logs: PathBuf,
    pub downloads: PathBuf,
    pub cache_root: PathBuf,
    pub history_db: PathBuf,
    pub email_db: PathBuf,
    pub finalized: PathBuf,
    pub finalized_fallback: PathBuf,
}

impl PathsConfig {
    /// Résolution historique sans racine explicite : les chemins relatifs sont
    /// conservés tels quels (relatifs au répertoire courant).
    pub fn resolve(&self) -> ResolvedPaths {
        self.resolve_from(Path::new(""))
    }

    /// Résout les chemins relatifs par rapport à `root` (généralement
    /// `server.workdir`) et dérive les chemins omis depuis `base`.
    pub fn resolve_from(&self, root: &Path) -> ResolvedPaths {
        let base = resolve_against(root, self.base.clone());
        let email_db = base.join("email_missions.sqlite3");
        ResolvedPaths {
            models: resolve_against(root, self.models.clone()),
            mission_overlays: self
                .mission_overlays
                .clone()
                .filter(|path| !path.as_os_str().is_empty())
                .map(|path| resolve_against(root, path)),
            projects: self
                .projects
                .clone()
                .map(|path| resolve_against(root, path))
                .unwrap_or_else(|| base.join("projets_extraits")),
            archives: self
                .archives
                .clone()
                .map(|path| resolve_against(root, path))
                .unwrap_or_else(|| base.join("archives")),
            logs: self
                .logs
                .clone()
                .map(|path| resolve_against(root, path))
                .unwrap_or_else(|| base.join("logs")),
            downloads: self
                .downloads
                .clone()
                .map(|path| resolve_against(root, path))
                .unwrap_or_else(|| base.join("downloads")),
            cache_root: resolve_against(root, self.cache_root.clone()),
            history_db: self
                .history_db
                .clone()
                .map(|path| resolve_against(root, path))
                .unwrap_or_else(|| base.join("download_history.sqlite3")),
            email_db,
            finalized: resolve_against(root, self.finalized.clone()),
            finalized_fallback: self
                .finalized_fallback
                .clone()
                .map(|path| resolve_against(root, path))
                .unwrap_or_else(|| base.join("_finalized_output")),
            base,
        }
    }
}

fn resolve_against(root: &Path, path: PathBuf) -> PathBuf {
    if path.is_absolute() || root.as_os_str().is_empty() {
        path
    } else {
        root.join(path)
    }
}
