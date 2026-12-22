//! Initialisation ONNX Runtime partagée par YuNet, PP-OCR, STEP2, ECAPA et
//! le détecteur de logos.
//!
//! ONNX Runtime ne s'initialise qu'une fois par processus : tous les moteurs
//! passent par le même `OnceLock` et le même préchargement CUDA `dlopen`
//! (`RTLD_GLOBAL`). Aucune mutation de `LD_LIBRARY_PATH` n'est effectuée :
//! glibc fige cette variable au démarrage, et la modifier à chaud dans un
//! processus multithread est un comportement indéfini. Les répertoires
//! `nvidia/*/lib` voisins du runtime explicite sont découverts et préchargés
//! avant l'initialisation des sessions CUDA.

use anyhow::{bail, Context, Result};
use ort::execution_providers::CPUExecutionProvider;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

struct OrtInitRecord {
    runtime: Option<PathBuf>,
    result: std::result::Result<(), String>,
}

static ORT_INIT: OnceLock<OrtInitRecord> = OnceLock::new();

fn normalized_runtime_path(onnxruntime: Option<&Path>) -> Option<PathBuf> {
    let runtime = onnxruntime.filter(|path| !path.as_os_str().is_empty())?;
    Some(std::fs::canonicalize(runtime).unwrap_or_else(|_| runtime.to_path_buf()))
}

fn describe_runtime(runtime: Option<&Path>) -> String {
    runtime
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "runtime système".into())
}

pub(crate) fn init_ort(onnxruntime: Option<&Path>) -> Result<()> {
    let requested = normalized_runtime_path(onnxruntime);
    let record = ORT_INIT.get_or_init(|| {
        let result = if let Some(runtime) = onnxruntime {
            ort::init_from(runtime.to_string_lossy().to_string())
                .commit()
                .map(|_| ())
                .map_err(|error| format!("chargement ONNX Runtime {}: {error}", runtime.display()))
        } else {
            ort::init()
                .commit()
                .map(|_| ())
                .map_err(|error| format!("initialisation ONNX Runtime système: {error}"))
        };
        OrtInitRecord {
            runtime: requested.clone(),
            result,
        }
    });
    if record.runtime != requested {
        tracing::warn!(
            initialise = %describe_runtime(record.runtime.as_deref()),
            demande = %describe_runtime(requested.as_deref()),
            "ONNX Runtime déjà initialisé dans ce processus ; le changement de runtime est ignoré"
        );
    }
    if let Err(message) = &record.result {
        bail!("{message}");
    }
    Ok(())
}

fn cuda_library_dirs(
    onnxruntime: Option<&Path>,
    cuda_lib_dirs: &[PathBuf],
    auto_cuda_libs: bool,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    if let Some(runtime) = onnxruntime {
        if let Some(parent) = runtime.parent() {
            if seen.insert(parent.to_path_buf()) {
                dirs.push(parent.to_path_buf());
            }
        }
        if auto_cuda_libs {
            for dir in discover_nvidia_libs(runtime) {
                if seen.insert(dir.clone()) {
                    dirs.push(dir);
                }
            }
        }
    }
    for dir in cuda_lib_dirs {
        if seen.insert(dir.clone()) {
            dirs.push(dir.clone());
        }
    }
    dirs
}

/// Prépare les bibliothèques CUDA puis initialise ONNX Runtime. Sans effet
/// GPU quand `cuda == false` (chemin CPU historique).
pub(crate) fn init_ort_with_cuda(
    onnxruntime: Option<&Path>,
    cuda: bool,
    cuda_lib_dirs: &[PathBuf],
    auto_cuda_libs: bool,
) -> Result<()> {
    if cuda {
        let dirs = cuda_library_dirs(onnxruntime, cuda_lib_dirs, auto_cuda_libs);
        preload_cuda_libraries_once(&dirs);
    }
    init_ort(onnxruntime)
}

#[cfg(unix)]
fn preload_cuda_libraries_once(dirs: &[PathBuf]) {
    use libloading::os::unix::{Library, RTLD_GLOBAL, RTLD_NOW};

    #[derive(Default)]
    struct PreloadState {
        scanned_dirs: HashSet<PathBuf>,
        loaded_paths: HashSet<PathBuf>,
        loaded_names: HashSet<String>,
        pending: HashSet<PathBuf>,
    }

    static PRELOAD: OnceLock<Mutex<PreloadState>> = OnceLock::new();
    if dirs.is_empty() {
        return;
    }
    let state = PRELOAD.get_or_init(|| Mutex::new(PreloadState::default()));
    let mut state = state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let mut discovered = Vec::new();
    let mut new_directory = false;
    for dir in dirs {
        let key = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
        if !state.scanned_dirs.insert(key) {
            continue;
        }
        new_directory = true;
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let is_capi = dir
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "capi");
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if is_capi && !name.starts_with("libonnxruntime_providers_shared") {
                continue;
            }
            if name.contains(".so") {
                discovered.push(path);
            }
        }
    }
    if !new_directory {
        return;
    }

    let mut candidate_map = std::collections::HashMap::new();
    let pending: Vec<PathBuf> = state.pending.drain().collect();
    for path in pending {
        let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if !state.loaded_paths.contains(&key) {
            candidate_map.insert(key, path);
        }
    }
    for path in discovered {
        let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if !state.loaded_paths.contains(&key) {
            candidate_map.entry(key).or_insert(path);
        }
    }
    let mut remaining: Vec<(PathBuf, PathBuf)> = candidate_map.into_iter().collect();
    remaining.sort_by(|left, right| left.0.cmp(&right.0));

    let mut loaded_any = false;
    loop {
        let mut next = Vec::new();
        let mut progress = false;
        for (key, path) in remaining {
            if state.loaded_paths.contains(&key) {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_string();
            if state.loaded_names.contains(&name) {
                continue;
            }
            let result = unsafe { Library::open(Some(&path), RTLD_NOW | RTLD_GLOBAL) };
            match result {
                Ok(library) => {
                    // Conservé chargé jusqu'à la fin du processus : l'édition
                    // de liens globale (`RTLD_GLOBAL`) doit rester visible des
                    // providers ONNX Runtime chargés plus tard.
                    std::mem::forget(library);
                    state.loaded_paths.insert(key);
                    state.loaded_names.insert(name);
                    loaded_any = true;
                    progress = true;
                }
                Err(error) => {
                    tracing::debug!(
                        library = %name,
                        error = %error,
                        "préchargement CUDA différé"
                    );
                    next.push((key, path));
                }
            }
        }
        if !progress || next.is_empty() {
            remaining = next;
            break;
        }
        remaining = next;
    }
    for (key, _) in remaining {
        state.pending.insert(key);
    }
    if !loaded_any && state.loaded_names.is_empty() && !dirs.is_empty() {
        tracing::warn!("aucune bibliothèque CUDA préchargée pour ONNX Runtime");
    }
}

#[cfg(not(unix))]
fn preload_cuda_libraries_once(_dirs: &[PathBuf]) {}

fn discover_nvidia_libs(runtime: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for ancestor in runtime.ancestors() {
        if ancestor.file_name().and_then(|name| name.to_str()) != Some("site-packages") {
            continue;
        }
        let nvidia = ancestor.join("nvidia");
        let Ok(entries) = std::fs::read_dir(&nvidia) else {
            continue;
        };
        for entry in entries.flatten() {
            let lib = entry.path().join("lib");
            if lib.is_dir() {
                dirs.push(lib);
            }
        }
        break;
    }
    dirs
}

pub(crate) fn cpu_session(
    model: &Path,
    onnxruntime: Option<&Path>,
    intra_threads: Option<usize>,
) -> Result<Session> {
    init_ort(onnxruntime)?;
    let mut builder = Session::builder()?
        .with_optimization_level(GraphOptimizationLevel::Level3)?
        .with_parallel_execution(false)?
        .with_memory_pattern(false)?
        .with_execution_providers([CPUExecutionProvider::default().build()])
        .context("enregistrement du provider CPU ONNX")?;
    if let Some(threads) = intra_threads {
        builder = builder
            .with_intra_threads(threads.max(1))
            .context("configuration des threads intra-op ONNX")?;
    }
    builder
        .commit_from_file(model)
        .with_context(|| format!("ouverture du modèle ONNX {}", model.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discover_nvidia_libs_only_reads_site_packages_siblings() {
        let dirs = discover_nvidia_libs(Path::new("/tmp/not-a-venv/lib/libonnxruntime.so"));
        assert!(dirs.is_empty());
    }

    #[test]
    fn cuda_library_dirs_deduplicate_runtime_parent_and_explicit_dirs() {
        let temp = tempfile::tempdir().unwrap();
        let capi = temp.path().join("capi");
        std::fs::create_dir_all(&capi).unwrap();
        let runtime = capi.join("libonnxruntime.so.1.23.2");
        std::fs::write(&runtime, b"").unwrap();
        let extra = temp.path().join("cuda-extra");
        let dirs = cuda_library_dirs(
            Some(&runtime),
            &[capi.clone(), extra.clone(), capi.clone()],
            false,
        );
        assert_eq!(dirs, vec![capi, extra]);
        assert!(cuda_library_dirs(None, &[], false).is_empty());
    }

    #[test]
    fn normalized_runtime_path_resolves_existing_file_and_keeps_none() {
        let temp = tempfile::tempdir().unwrap();
        let runtime = temp.path().join("libonnxruntime.so");
        std::fs::write(&runtime, b"").unwrap();
        assert_eq!(
            normalized_runtime_path(Some(&runtime)),
            Some(std::fs::canonicalize(&runtime).unwrap())
        );
        assert_eq!(normalized_runtime_path(None), None);
        assert_eq!(normalized_runtime_path(Some(Path::new(""))), None);
    }
}
