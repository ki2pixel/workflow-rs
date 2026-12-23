//! Aides partagées pour les missions client, les dossiers STEP8 et le
//! déclenchement SDM par mission (D-080).

use anyhow::Result;
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use workflow_core::mission::ClientMission;
use workflow_core::Config;
use workflow_ingest::email::{EmailMissionStore, EmailProxyClient};

use crate::commands::block_on_cli_result;

pub(crate) fn email_db_path(config: &Config) -> PathBuf {
    config.resolved_paths().email_db
}

pub(crate) fn open_email_store(config: &Config) -> Result<EmailMissionStore> {
    Ok(EmailMissionStore::open(&email_db_path(config))?)
}

pub(crate) fn email_client(config: &Config) -> Result<EmailProxyClient> {
    if !config.email_proxy.enabled {
        anyhow::bail!(
            "email_proxy.enabled = false : activer la section [email_proxy] pour interroger le réseau"
        );
    }
    Ok(EmailProxyClient::new(&config.email_proxy)?)
}

/// Vidéos sources d'un dossier : fichiers analysés (`_tracking.json`,
/// `.json` ou `.csv`), à l'exclusion des assets de mission (`MSL1.mov`).
pub(crate) fn email_source_videos(folder: &Path) -> Result<Vec<PathBuf>> {
    let docs = folder.join("docs");
    if !docs.is_dir() {
        anyhow::bail!("dossier docs introuvable: {}", docs.display());
    }
    let mut videos = Vec::new();
    for entry in std::fs::read_dir(&docs)? {
        let path = entry?.path();
        if !path.is_file() {
            continue;
        }
        let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
            continue;
        };
        if !workflow_core::mission::VIDEO_EXTENSIONS
            .iter()
            .any(|candidate| extension.eq_ignore_ascii_case(candidate))
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let analyzed = docs.join(format!("{stem}_tracking.json")).is_file()
            || docs.join(format!("{stem}.json")).is_file()
            || docs.join(format!("{stem}.csv")).is_file();
        if analyzed {
            videos.push(path);
        }
    }
    videos.sort();
    Ok(videos)
}

pub(crate) fn latest_step7_manifest(logs_dir: &Path) -> Option<PathBuf> {
    let step7_dir = logs_dir.join("step7");
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(step7_dir)
        .ok()?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        name.starts_with("finalized_projects_") && name.ends_with(".json")
                    })
        })
        .map(|path| {
            let modified = std::fs::metadata(&path)
                .and_then(|metadata| metadata.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            (modified, path)
        })
        .collect();
    candidates.sort_by_key(|(modified, _)| *modified);
    candidates.pop().map(|(_, path)| path)
}

pub(crate) fn folders_from_manifest(manifest: &Path) -> Vec<PathBuf> {
    let Ok(bytes) = std::fs::read(manifest) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return Vec::new();
    };
    value
        .get("projects")
        .and_then(Value::as_array)
        .map(|projects| {
            projects
                .iter()
                .filter_map(|entry| entry.get("path").and_then(Value::as_str))
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn mission_folders_for_step8(
    manual: &[PathBuf],
    manifest: Option<&Path>,
    logs_dir: &Path,
) -> Vec<PathBuf> {
    if !manual.is_empty() {
        return manual.to_vec();
    }
    let path = manifest
        .map(Path::to_path_buf)
        .or_else(|| latest_step7_manifest(logs_dir));
    path.as_deref()
        .map(folders_from_manifest)
        .unwrap_or_default()
}

pub(crate) fn folder_for_project(project: &Path) -> PathBuf {
    let parent = project.parent().unwrap_or_else(|| Path::new("."));
    if parent
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "projets" || name == "projets_extraits")
    {
        parent
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| parent.to_path_buf())
    } else {
        parent.to_path_buf()
    }
}

/// Charge les missions des lots présents dans les dossiers. Toute erreur
/// réseau est journalisée et ne bloque jamais le pipeline.
pub(crate) fn load_missions_for_folders(
    config: &Config,
    folders: &[PathBuf],
    global_fallback: bool,
) -> Vec<ClientMission> {
    if !config.email_proxy.enabled || folders.is_empty() {
        return Vec::new();
    }
    let store = match open_email_store(config) {
        Ok(store) => store,
        Err(error) => {
            tracing::warn!("email: cache indisponible: {error:#}");
            return Vec::new();
        }
    };
    let lots: std::collections::HashSet<u32> = folders
        .iter()
        .filter_map(|folder| ClientMission::lot_from_folder(folder))
        .collect();
    if lots.is_empty() && !global_fallback {
        return Vec::new();
    }
    let client = match EmailProxyClient::new(&config.email_proxy) {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!("email: client indisponible: {error:#}");
            return Vec::new();
        }
    };
    match block_on_cli_result(client.sync(&store, config.email_proxy.index_limit, false)) {
        Ok(report) => tracing::info!(
            "email: {} entrée(s), {} détail(s), {} erreur(s)",
            report.index_entries,
            report.fetched,
            report.errors.len()
        ),
        Err(error) => tracing::warn!("email: synchronisation impossible: {error:#}"),
    }
    if let Err(error) = store.purge_retention(config.email_proxy.retention_days) {
        tracing::warn!("email: purge impossible: {error:#}");
    }
    let missions = collect_missions_from_store(config, &store, &lots, global_fallback);
    tracing::info!(
        "email: {} mission(s) chargée(s) pour {} dossier(s) (fallback global: {global_fallback})",
        missions.len(),
        folders.len()
    );
    missions
}

fn collect_missions_from_store(
    config: &Config,
    store: &EmailMissionStore,
    lots: &HashSet<u32>,
    global_fallback: bool,
) -> Vec<ClientMission> {
    let mut missions = Vec::new();
    let mut seen = HashSet::new();
    let loaded_lots: Vec<u32> = lots.iter().copied().collect();
    for &lot in lots {
        for mission in store.list_for_lot(lot).unwrap_or_default() {
            if seen.insert(mission.id.clone()) && mission_allowed(config, &mission) {
                missions.push(mission);
            }
        }
    }
    if global_fallback {
        // Le fallback par titre a besoin des missions des autres lots. La purge
        // de rétention borne déjà la fenêtre ; le cutoff temporel A7 protège
        // les rejeux. Les lots déjà chargés sont exclus pour ne pas relire
        // leurs corps une seconde fois.
        for mission in store
            .list_excluding_lots(&loaded_lots, 2_000)
            .unwrap_or_default()
        {
            if seen.insert(mission.id.clone()) && mission_allowed(config, &mission) {
                missions.push(mission);
            }
        }
    }
    missions
}

/// Vrai si l'expéditeur respecte le garde-fou média-solution.
pub(crate) fn mission_allowed(config: &Config, mission: &ClientMission) -> bool {
    if config.email_proxy.require_media_solution
        && !mission.sender_masked.is_empty()
        && !mission.sender_masked.ends_with("@media-solution.fr")
    {
        tracing::warn!(
            mission = %mission.id,
            sender = %mission.sender_masked,
            "email: expéditeur hors média-solution, mission ignorée"
        );
        return false;
    }
    true
}

/// Applique le même filtre d'expéditeur que `load_missions_for_folders`, pour
/// que le bypass d'étape et le post-traitement voient la même mission.
pub(crate) fn filter_media_solution_missions(
    config: &Config,
    missions: Vec<ClientMission>,
) -> Vec<ClientMission> {
    missions
        .into_iter()
        .filter(|mission| {
            !config.email_proxy.require_media_solution
                || mission.sender_masked.is_empty()
                || mission.sender_masked.ends_with("@media-solution.fr")
        })
        .collect()
}

/// Missions du cache local, sans réseau. Utilisé par STEP2 à STEP7 pour le
/// déclenchement SDM par mission (D-080). Une base absente ou illisible donne
/// un vecteur vide : le nommage reste le seul déclencheur, sans régression.
pub(crate) fn load_cached_missions(config: &Config) -> Vec<ClientMission> {
    if !config.email_proxy.enabled {
        return Vec::new();
    }
    let path = email_db_path(config);
    if !path.is_file() {
        return Vec::new();
    }
    let store = match EmailMissionStore::open(&path) {
        Ok(store) => store,
        Err(error) => {
            tracing::warn!("email: cache local indisponible: {error:#}");
            return Vec::new();
        }
    };
    match store.list(1000) {
        Ok(missions) => filter_media_solution_missions(config, missions),
        Err(error) => {
            tracing::warn!("email: lecture du cache local impossible: {error:#}");
            Vec::new()
        }
    }
}

/// Missions utiles au bypass STEP2 à STEP7. `sync` n'est activé que pour
/// STEP2, premier maillon de la chaîne : les étapes suivantes relisent le
/// cache rempli une seule fois.
pub(crate) fn load_template_missions(config: &Config, sync: bool) -> Vec<ClientMission> {
    if !config.steps.step8.post.mission_template || !config.email_proxy.enabled {
        return Vec::new();
    }
    if !sync {
        return load_cached_missions(config);
    }
    let store = match open_email_store(config) {
        Ok(store) => store,
        Err(error) => {
            tracing::warn!("email: cache indisponible: {error:#}");
            return Vec::new();
        }
    };
    match EmailProxyClient::new(&config.email_proxy) {
        Ok(client) => {
            match block_on_cli_result(client.sync(&store, config.email_proxy.index_limit, false)) {
                Ok(report) => tracing::info!(
                    "email: {} entrée(s), {} détail(s), {} erreur(s)",
                    report.index_entries,
                    report.fetched,
                    report.errors.len()
                ),
                Err(error) => {
                    tracing::warn!("email: synchronisation impossible: {error:#}");
                }
            }
        }
        Err(error) => tracing::warn!("email: client indisponible: {error:#}"),
    }
    filter_media_solution_missions(config, store.list(1000).unwrap_or_default())
}

/// Bypass direct configuré, enrichi des missions locales quand D-080 est actif.
pub(crate) fn template_bypass(
    config: &Config,
    sync_missions: bool,
) -> workflow_steps::template::Bypass {
    template_bypass_with(config, sync_missions, false)
}

pub(crate) fn template_bypass_with(
    config: &Config,
    sync_missions: bool,
    force: bool,
) -> workflow_steps::template::Bypass {
    if !(force || config.steps.step8.post.direct) {
        return workflow_steps::template::Bypass::default();
    }
    let bypass = workflow_steps::template::Bypass::from_config(&config.steps.step8.post);
    if !config.steps.step8.post.mission_template {
        return bypass;
    }
    bypass.with_missions(&load_template_missions(config, sync_missions))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, SystemTime};

    fn stored_mission(id: &str, lot: u32, sender: &str) -> ClientMission {
        ClientMission {
            id: id.into(),
            lot,
            subject: format!("Lot {lot}"),
            sender_masked: sender.into(),
            ..ClientMission::default()
        }
    }

    #[test]
    fn mission_folders_for_step8_honours_manual_manifest_and_latest_log() {
        let dir = tempfile::tempdir().unwrap();
        let manual = vec![dir.path().join("manual")];
        assert_eq!(mission_folders_for_step8(&manual, None, dir.path()), manual);

        let manifest = dir.path().join("manifest.json");
        fs::write(
            &manifest,
            r#"{"projects":[{"path":"/a/one"},{"path":"/a/two"}]}"#,
        )
        .unwrap();
        assert_eq!(
            mission_folders_for_step8(&[], Some(&manifest), dir.path()),
            vec![PathBuf::from("/a/one"), PathBuf::from("/a/two")]
        );
        assert!(mission_folders_for_step8(&[], None, dir.path()).is_empty());

        let step7 = dir.path().join("logs/step7");
        fs::create_dir_all(&step7).unwrap();
        let older = step7.join("finalized_projects_1.json");
        let newer = step7.join("finalized_projects_2.json");
        fs::write(&older, r#"{"projects":[{"path":"/old"}]}"#).unwrap();
        fs::write(&newer, r#"{"projects":[{"path":"/new"}]}"#).unwrap();
        let now = SystemTime::now();
        fs::File::options()
            .write(true)
            .open(&older)
            .unwrap()
            .set_modified(now - Duration::from_secs(60))
            .unwrap();
        fs::File::options()
            .write(true)
            .open(&newer)
            .unwrap()
            .set_modified(now)
            .unwrap();
        assert_eq!(
            mission_folders_for_step8(&[], None, &dir.path().join("logs")),
            vec![PathBuf::from("/new")]
        );
    }

    #[test]
    fn load_missions_for_folders_guards_disabled_empty_and_lotless_inputs() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("300 Test");
        fs::create_dir_all(&folder).unwrap();
        let mut config = Config::default();
        config.paths.base = dir.path().join("runtime");
        config.email_proxy.db = PathBuf::new();
        config.email_proxy.url = String::new();

        assert!(
            load_missions_for_folders(&config, std::slice::from_ref(&folder), false).is_empty()
        );
        config.email_proxy.enabled = true;
        assert!(load_missions_for_folders(&config, &[], false).is_empty());
        assert!(
            load_missions_for_folders(&config, &[dir.path().join("sans-lot")], false).is_empty()
        );
        assert!(load_missions_for_folders(&config, &[folder], false).is_empty());
    }

    #[test]
    fn mission_loading_filters_senders_and_supports_global_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.paths.base = dir.path().join("runtime");
        config.email_proxy.db = PathBuf::new();
        config.email_proxy.require_media_solution = true;
        let store = open_email_store(&config).unwrap();
        let stamp = "2026-12-23T00:00:00+00:00";
        store
            .upsert(&stored_mission("m1", 300, "a@media-solution.fr"), stamp)
            .unwrap();
        store
            .upsert(&stored_mission("m2", 300, "x@example.com"), stamp)
            .unwrap();
        store
            .upsert(&stored_mission("m3", 400, "b@media-solution.fr"), stamp)
            .unwrap();

        let mut lots = HashSet::new();
        lots.insert(300);
        let local = collect_missions_from_store(&config, &store, &lots, false);
        assert_eq!(
            local
                .iter()
                .map(|mission| mission.id.as_str())
                .collect::<Vec<_>>(),
            vec!["m1"]
        );
        let with_fallback = collect_missions_from_store(&config, &store, &lots, true);
        let mut ids: Vec<&str> = with_fallback
            .iter()
            .map(|mission| mission.id.as_str())
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, vec!["m1", "m3"]);
    }
}
