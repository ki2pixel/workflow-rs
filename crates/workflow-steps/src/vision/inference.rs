//! Initialisation ONNX Runtime partagée par YuNet et PP-OCR.
//!
//! ONNX Runtime ne s'initialise qu'une fois par processus : les contrôles
//! partagent donc le même `OnceLock`. Le runtime est explicite (`--onnxruntime`)
//! ou celui du système. Les sessions restent CPU, avec un nombre de threads
//! intra-op configurable pour le mode lot : le QA tourne à côté du pipeline,
//! sans verrou matériel ni GPU. Le gate OCR du post peut en revanche demander
//! explicitement le provider CUDA avec préchargement des bibliothèques
//! `nvidia/*/lib` voisines du runtime.

use crate::vision::logo_detector::ExecutionDevice;
use anyhow::{bail, Context, Result};
use ort::execution_providers::CPUExecutionProvider;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use std::env;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub(crate) fn init_ort(onnxruntime: Option<&Path>) -> Result<()> {
    static ORT_INIT: OnceLock<Result<(), String>> = OnceLock::new();
    let initialized = ORT_INIT.get_or_init(|| {
        if let Some(runtime) = onnxruntime {
            ort::init_from(runtime.to_string_lossy().to_string())
                .commit()
                .map(|_| ())
                .map_err(|error| format!("chargement ONNX Runtime {}: {error}", runtime.display()))
        } else {
            ort::init()
                .commit()
                .map(|_| ())
                .map_err(|error| format!("initialisation ONNX Runtime système: {error}"))
        }
    });
    if let Err(message) = initialized {
        bail!("{message}");
    }
    Ok(())
}

/// Prépare `LD_LIBRARY_PATH` et les bibliothèques CUDA puis initialise ONNX
/// Runtime. Sans effet GPU quand `device == Cpu` (chemin CPU historique).
pub(crate) fn init_ort_with_cuda(
    onnxruntime: Option<&Path>,
    device: ExecutionDevice,
    cuda_lib_dirs: &[PathBuf],
    auto_cuda_libs: bool,
) -> Result<()> {
    if device == ExecutionDevice::Cuda {
        configure_library_paths(onnxruntime, cuda_lib_dirs, auto_cuda_libs)?;
    }
    init_ort(onnxruntime)
}

fn configure_library_paths(
    onnxruntime: Option<&Path>,
    cuda_lib_dirs: &[PathBuf],
    auto_cuda_libs: bool,
) -> Result<()> {
    let mut dirs = Vec::new();
    if let Some(runtime) = onnxruntime {
        if let Some(parent) = runtime.parent() {
            dirs.push(parent.to_path_buf());
        }
        if auto_cuda_libs {
            dirs.extend(discover_nvidia_libs(runtime));
        }
    }
    dirs.extend(cuda_lib_dirs.iter().cloned());
    if onnxruntime.is_none() || dirs.is_empty() {
        return Ok(());
    }
    let variable = if cfg!(windows) {
        "PATH"
    } else {
        "LD_LIBRARY_PATH"
    };
    let mut paths = dirs.clone();
    if let Some(existing) = env::var_os(variable) {
        paths.extend(env::split_paths(&existing));
    }
    let joined = env::join_paths(paths)
        .with_context(|| format!("construction de {variable} pour ONNX Runtime"))?;
    env::set_var(variable, joined);
    // Le loader glibc fige `LD_LIBRARY_PATH` au démarrage : les bibliothèques
    // CUDA/cuDNN sont préchargées en RTLD_GLOBAL avant ONNX Runtime.
    preload_cuda_libraries(&dirs);
    Ok(())
}

#[cfg(unix)]
fn preload_cuda_libraries(dirs: &[PathBuf]) {
    use libloading::os::unix::{Library, RTLD_GLOBAL, RTLD_NOW};
    use std::collections::HashSet;

    let mut candidates = Vec::new();
    for dir in dirs {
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
                candidates.push(path);
            }
        }
    }
    candidates.sort();

    let mut loaded = HashSet::new();
    let mut remaining = candidates;
    loop {
        let mut next = Vec::new();
        let mut progress = false;
        for path in remaining {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_string();
            if loaded.contains(&name) {
                continue;
            }
            let result = unsafe { Library::open(Some(&path), RTLD_NOW | RTLD_GLOBAL) };
            match result {
                Ok(library) => {
                    std::mem::forget(library);
                    loaded.insert(name);
                    progress = true;
                }
                Err(error) => {
                    next.push(path);
                    tracing::debug!(
                        library = %name,
                        error = %error,
                        "préchargement CUDA différé"
                    );
                }
            }
        }
        if !progress || next.is_empty() {
            break;
        }
        remaining = next;
    }
    if loaded.is_empty() {
        tracing::warn!("aucune bibliothèque CUDA préchargée pour ONNX Runtime");
    }
}

#[cfg(not(unix))]
fn preload_cuda_libraries(_dirs: &[PathBuf]) {}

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
}
