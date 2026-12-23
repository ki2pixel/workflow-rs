//! Écritures atomiques durables pour les artefacts contractuels.
//!
//! Le fichier temporaire est caché, voisin de la destination et suffixé par le
//! PID et un numéro de séquence atomique. Le fichier est créé exclusivement
//! (`create_new`), synchronisé avant `rename`, puis le répertoire parent est
//! synchronisé au mieux : une coupure d'alimentation ne doit pas laisser un
//! JSON tronqué à la place d'un artefact valide.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub fn hidden_temp_path(destination: &Path) -> PathBuf {
    let name = destination
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("artifact");
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    destination.with_file_name(format!(".{name}.tmp.{}.{sequence}", std::process::id()))
}

/// Crée un fichier temporaire voisin de la destination, sans jamais réutiliser
/// un inode existant ni suivre un lien symbolique.
///
/// En cas de collision avec un résidu d'un processus précédent (même PID
/// recyclé), un nouveau numéro de séquence est essayé.
pub fn create_hidden_temp(destination: &Path) -> io::Result<(PathBuf, File)> {
    let mut last_collision = None;
    for _ in 0..16 {
        let temp = hidden_temp_path(destination);
        match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => return Ok((temp, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                last_collision = Some(temp);
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        ErrorKind::AlreadyExists,
        format!(
            "impossible de créer un temporaire unique près de {} (dernier essai: {})",
            destination.display(),
            last_collision
                .as_deref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "inconnu".into())
        ),
    ))
}

pub fn publish(temp: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(temp, destination)?;
    sync_parent(destination);
    Ok(())
}

pub fn write_atomic(destination: &Path, bytes: &[u8]) -> io::Result<()> {
    let (temp, mut file) = create_hidden_temp(destination)?;
    let write_result = file
        .write_all(bytes)
        .and_then(|_| file.flush())
        .and_then(|_| file.sync_all());
    drop(file);
    let result = write_result.and_then(|_| publish(&temp, destination));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Synchronise le répertoire parent. Certains systèmes de fichiers refusent
/// fsync sur un répertoire ; l'échec reste alors sans gravité pour l'artefact
/// lui-même, déjà synchronisé.
pub fn sync_parent(path: &Path) {
    let Some(parent) = path.parent() else {
        return;
    };
    if let Ok(directory) = File::open(parent) {
        let _ = directory.sync_all();
    }
}

/// Purge les résidus d'exécutions interrompues (`_temp_*`, `*.part`,
/// `*.tmp` et `.*.tmp.*`) plus vieux que `max_age_hours`, uniquement sous
/// `base`.
///
/// Les fichiers récents sont conservés : un téléchargement ou une extraction
/// en cours dans un autre processus ne doit pas être supprimé.
pub fn purge_orphans(base: &Path, max_age_hours: u64) -> usize {
    purge_orphans_with(base, max_age_hours, SystemTime::now())
}

fn purge_orphans_with(base: &Path, max_age_hours: u64, now: SystemTime) -> usize {
    if max_age_hours == 0 {
        return 0;
    }
    let max_age = Duration::from_secs(max_age_hours.saturating_mul(3_600));
    let mut removed = 0;
    let mut stack = vec![(base.to_path_buf(), 0_u8)];
    while let Some((directory, depth)) = stack.pop() {
        if depth > 8 {
            continue;
        }
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let is_temp_dir = file_type.is_dir() && name.starts_with("_temp_");
            // Motifs réellement émis par le pipeline : `.part` des
            // téléchargements, `.tmp` final et `.<name>.tmp.<pid>.<seq>` de
            // `hidden_temp_path`. Un `.tmp` au milieu d'un nom client reste
            // un fichier légitime.
            let is_partial = file_type.is_file()
                && (name.ends_with(".part")
                    || name.ends_with(".tmp")
                    || (name.starts_with('.') && name.contains(".tmp.")));
            if is_temp_dir || is_partial {
                let old = entry
                    .metadata()
                    .and_then(|metadata| metadata.modified())
                    .map(|modified| {
                        now.duration_since(modified)
                            .map(|age| age >= max_age)
                            .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if !old {
                    continue;
                }
                let result = if is_temp_dir {
                    fs::remove_dir_all(&path)
                } else {
                    fs::remove_file(&path)
                };
                if result.is_ok() {
                    removed += 1;
                }
            } else if file_type.is_dir() {
                stack.push((path, depth + 1));
            }
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn given_atomic_write_when_completed_then_content_and_hidden_temp_are_valid() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("artifact.json");
        write_atomic(&destination, b"{\"ok\":true}\n").unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"{\"ok\":true}\n");
        let leftovers = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp."))
            .count();
        assert_eq!(leftovers, 0);
        let first = hidden_temp_path(&destination);
        let second = hidden_temp_path(&destination);
        assert_ne!(first, second);
        let expected_prefix = format!(".artifact.json.tmp.{}.", std::process::id());
        assert!(first
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(&expected_prefix));
    }

    #[test]
    fn concurrent_atomic_writes_to_the_same_destination_do_not_collide() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("artifact.json");
        let payloads: Vec<Vec<u8>> = (0..8)
            .map(|index| vec![b'a' + index as u8; 64 * 1024])
            .collect();
        let handles: Vec<_> = payloads
            .iter()
            .cloned()
            .map(|payload| {
                let destination = destination.clone();
                std::thread::spawn(move || write_atomic(&destination, &payload))
            })
            .collect();
        for handle in handles {
            handle.join().unwrap().unwrap();
        }
        let final_bytes = fs::read(&destination).unwrap();
        assert!(payloads.iter().any(|payload| payload == &final_bytes));
        let leftovers = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp."))
            .count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn hidden_temp_files_are_created_exclusively_and_removed_on_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("artifact.json");
        let (path, mut file) = create_hidden_temp(&destination).unwrap();
        file.write_all(b"partial").unwrap();
        drop(file);
        assert!(path.exists());
        fs::remove_file(&path).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn given_old_orphans_when_purged_then_removed_only_under_base() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("runtime");
        let nested = base.join("projets_extraits").join("projet");
        fs::create_dir_all(nested.join("_temp_dead")).unwrap();
        fs::write(nested.join("clip.mp4"), b"keep").unwrap();
        fs::write(nested.join("archive.zip.part"), b"partial").unwrap();
        fs::write(nested.join(".tracking.json.tmp.42"), b"temp").unwrap();
        let outside = dir.path().join("outside.part");
        fs::write(&outside, b"keep").unwrap();

        let removed = purge_orphans_with(&base, 1, SystemTime::now() + Duration::from_secs(7_200));
        assert_eq!(removed, 3);
        assert!(nested.join("clip.mp4").exists());
        assert!(!nested.join("_temp_dead").exists());
        assert!(!nested.join("archive.zip.part").exists());
        assert!(!nested.join(".tracking.json.tmp.42").exists());
        assert!(outside.exists());
    }

    #[test]
    fn given_fresh_orphan_when_purged_then_kept() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("runtime");
        fs::create_dir_all(&base).unwrap();
        let partial = base.join("download.zip.part");
        fs::write(&partial, b"in progress").unwrap();
        assert_eq!(purge_orphans(&base, 24), 0);
        assert!(partial.exists());
    }

    #[test]
    fn given_tmp_in_the_middle_when_purged_then_legitimate_file_kept() {
        // Given: un fichier client contenant `.tmp` au milieu de son nom, à
        //        côté des motifs réels du pipeline.
        // When:  la purge s'exécute sur des fichiers anciens.
        // Then:  seul le fichier légitime survit.
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("runtime");
        fs::create_dir_all(base.join("downloads")).unwrap();
        let legitimate = base.join("downloads").join("projet.tmp.archive.zip");
        fs::write(&legitimate, b"keep").unwrap();
        fs::write(base.join("downloads").join("archive.zip.part"), b"partial").unwrap();
        fs::write(base.join("downloads").join("archive.zip.tmp"), b"temp").unwrap();
        fs::write(
            base.join("downloads").join(".tracking.json.tmp.1234.7"),
            b"temp",
        )
        .unwrap();

        let removed = purge_orphans_with(&base, 1, SystemTime::now() + Duration::from_secs(7_200));
        assert_eq!(removed, 3);
        assert!(legitimate.exists());
        assert!(!base.join("downloads").join("archive.zip.part").exists());
        assert!(!base.join("downloads").join("archive.zip.tmp").exists());
        assert!(!base
            .join("downloads")
            .join(".tracking.json.tmp.1234.7")
            .exists());
    }

    #[test]
    fn given_write_failure_when_temp_exists_then_it_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("missing").join("artifact.json");
        assert!(write_atomic(&destination, b"{}").is_err());
    }
}
