//! Manifeste SHA-256 des bibliothèques natives ONNX Runtime / CUDA / cuDNN.
//!
//! Le runtime GPU et les bibliothèques CUDA/cuDNN sont configurés hors du
//! dépôt (venv local ou répertoire figé), mais leur intégrité est contrôlée
//! avant tout `dlopen` par `vision::inference`. Le manifeste versionné
//! `assets/models/native/manifest.toml` reste la référence d'empreintes.

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Manifeste natif embarqué dans le binaire.
pub const NATIVE_MANIFEST: &str = include_str!("../../../../assets/models/native/manifest.toml");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeManifest {
    version: u32,
    #[serde(default, rename = "library")]
    libraries: Vec<ManifestLibrary>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestLibrary {
    role: String,
    group: String,
    file: String,
    origin: String,
    size: u64,
    sha256: String,
    purpose: String,
}

impl ManifestLibrary {
    fn verify(&self, path: &Path, verified: &mut Vec<String>) -> Result<()> {
        let metadata = std::fs::metadata(path)
            .with_context(|| format!("bibliothèque native absente: {}", path.display()))?;
        if !metadata.is_file() {
            bail!(
                "bibliothèque native invalide (pas un fichier): {}",
                path.display()
            );
        }
        if metadata.len() != self.size {
            bail!(
                "taille non conforme pour {} ({}): attendu {}, trouvé {}",
                self.role,
                path.display(),
                self.size,
                metadata.len()
            );
        }
        let digest = sha256_file(path)?;
        if !digest.eq_ignore_ascii_case(&self.sha256) {
            bail!(
                "SHA-256 non conforme pour {} ({}): attendu {}, trouvé {}",
                self.role,
                path.display(),
                self.sha256,
                digest
            );
        }
        verified.push(self.role.clone());
        Ok(())
    }
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("ouverture de {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 1024 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .with_context(|| format!("lecture de {}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn valid_group(group: &str) -> bool {
    matches!(
        group,
        "onnxruntime_cpu" | "onnxruntime_gpu" | "onnxruntime_gpu_provider" | "cuda"
    )
}

fn parse_manifest(text: &str) -> Result<NativeManifest> {
    let manifest: NativeManifest =
        toml::from_str(text).context("lecture du manifeste natif des bibliothèques")?;
    if manifest.version != 1 {
        bail!(
            "version de manifeste natif non supportée: {} (attendu 1)",
            manifest.version
        );
    }
    if manifest.libraries.is_empty() {
        bail!("manifeste natif vide");
    }
    let mut roles = HashSet::new();
    for library in &manifest.libraries {
        if !roles.insert(library.role.as_str()) {
            bail!("rôle dupliqué dans le manifeste natif: {}", library.role);
        }
        if !valid_group(&library.group) {
            bail!(
                "groupe inconnu dans le manifeste natif pour {}: {}",
                library.role,
                library.group
            );
        }
        if library.file.is_empty() || library.file.contains('/') {
            bail!(
                "nom de fichier invalide dans le manifeste natif: {}",
                library.file
            );
        }
        if library.size == 0 {
            bail!(
                "taille invalide dans le manifeste natif pour {}",
                library.role
            );
        }
        if library.origin.trim().is_empty() || library.purpose.trim().is_empty() {
            bail!(
                "provenance ou usage vide dans le manifeste natif pour {}",
                library.role
            );
        }
        if library.sha256.len() != 64
            || !library.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            bail!(
                "SHA-256 invalide dans le manifeste natif pour {}",
                library.role
            );
        }
    }
    Ok(manifest)
}

/// Découvre les répertoires `nvidia/*/lib` voisins d'un runtime installé
/// dans un `site-packages` Python.
pub(crate) fn discover_nvidia_libs(runtime: &Path) -> Vec<PathBuf> {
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

pub(crate) fn cuda_library_dirs(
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

/// Vérifie le runtime ONNX Runtime et ses dépendances contre un manifeste.
///
/// Retourne la liste des rôles vérifiés. `require_cuda` exige un runtime GPU
/// ainsi que l'empreinte de chaque bibliothèque CUDA/cuDNN du manifeste.
pub fn verify_runtime_manifest(
    manifest_text: &str,
    runtime: &Path,
    cuda_dirs: &[PathBuf],
    require_cuda: bool,
) -> Result<Vec<String>> {
    let manifest = parse_manifest(manifest_text)?;
    let runtime_name = runtime
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| anyhow!("nom de runtime ONNX invalide: {}", runtime.display()))?;
    let runtime_entries: Vec<&ManifestLibrary> = manifest
        .libraries
        .iter()
        .filter(|library| {
            library.file == runtime_name
                && matches!(
                    library.group.as_str(),
                    "onnxruntime_cpu" | "onnxruntime_gpu"
                )
        })
        .collect();
    if runtime_entries.is_empty() {
        let expected: Vec<&str> = manifest
            .libraries
            .iter()
            .filter(|library| library.group.starts_with("onnxruntime_"))
            .map(|library| library.file.as_str())
            .collect();
        bail!(
            "runtime ONNX Runtime non répertorié dans le manifeste natif: {} (attendu: {:?})",
            runtime.display(),
            expected
        );
    }

    let metadata = std::fs::metadata(runtime)
        .with_context(|| format!("runtime ONNX Runtime absent: {}", runtime.display()))?;
    if !metadata.is_file() {
        bail!(
            "runtime ONNX Runtime invalide (pas un fichier): {}",
            runtime.display()
        );
    }
    let actual_size = metadata.len();
    if !runtime_entries
        .iter()
        .any(|entry| entry.size == actual_size)
    {
        let sizes: Vec<u64> = runtime_entries.iter().map(|entry| entry.size).collect();
        bail!(
            "taille non conforme pour le runtime ONNX Runtime {}: attendu {:?}, trouvé {}",
            runtime.display(),
            sizes,
            actual_size
        );
    }
    let actual_hash = sha256_file(runtime)?;
    let matched = runtime_entries
        .iter()
        .find(|entry| entry.sha256.eq_ignore_ascii_case(&actual_hash))
        .ok_or_else(|| {
            anyhow!(
                "SHA-256 non conforme pour le runtime ONNX Runtime {}: attendu un de {:?}, trouvé {}",
                runtime.display(),
                runtime_entries
                    .iter()
                    .map(|entry| entry.sha256.as_str())
                    .collect::<Vec<_>>(),
                actual_hash
            )
        })?;
    let mut verified = vec![matched.role.clone()];

    if require_cuda && matched.group != "onnxruntime_gpu" {
        bail!(
            "runtime ONNX Runtime {} classé {} ne peut pas être utilisé avec CUDA",
            runtime.display(),
            matched.group
        );
    }

    if matched.group == "onnxruntime_gpu" {
        let provider_dir = runtime.parent().unwrap_or_else(|| Path::new("."));
        for provider in manifest
            .libraries
            .iter()
            .filter(|library| library.group == "onnxruntime_gpu_provider")
        {
            provider.verify(&provider_dir.join(&provider.file), &mut verified)?;
        }
    }

    if require_cuda {
        let mut candidates: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for dir in cuda_dirs {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                candidates.entry(name.to_string()).or_default().push(path);
            }
        }
        for library in manifest
            .libraries
            .iter()
            .filter(|library| library.group == "cuda")
        {
            let Some(paths) = candidates.get(&library.file) else {
                bail!(
                    "bibliothèque CUDA requise absente ({}): {} (recherchée dans {:?})",
                    library.role,
                    library.file,
                    cuda_dirs
                );
            };
            let mut failure = None;
            let mut matched = false;
            for path in paths {
                let mut ignored = Vec::new();
                match library.verify(path, &mut ignored) {
                    Ok(()) => {
                        verified.push(library.role.clone());
                        matched = true;
                        break;
                    }
                    Err(error) => failure = Some(error),
                }
            }
            if !matched {
                return Err(failure.unwrap_or_else(|| {
                    anyhow!("bibliothèque CUDA absente du manifeste: {}", library.role)
                }));
            }
        }
    }

    Ok(verified)
}

/// Vérifie un runtime à partir des chemins configurés (découverte
/// `nvidia/*/lib` optionnelle) et retourne les rôles vérifiés.
pub fn verify_runtime_paths(
    runtime: &Path,
    require_cuda: bool,
    cuda_lib_dirs: &[PathBuf],
    auto_cuda_libs: bool,
) -> Result<Vec<String>> {
    let dirs = cuda_library_dirs(Some(runtime), cuda_lib_dirs, auto_cuda_libs);
    verify_runtime_manifest(NATIVE_MANIFEST, runtime, &dirs, require_cuda)
}

static VERIFIED_RUNTIMES: OnceLock<Mutex<HashMap<PathBuf, bool>>> = OnceLock::new();

/// Vérification mémoïsée par processus pour ne pas re-hacher les mêmes
/// bibliothèques à chaque initialisation de moteur.
pub(crate) fn verify_runtime_once(
    runtime: &Path,
    cuda_dirs: &[PathBuf],
    require_cuda: bool,
) -> Result<()> {
    let key = std::fs::canonicalize(runtime).unwrap_or_else(|_| runtime.to_path_buf());
    let cache = VERIFIED_RUNTIMES.get_or_init(|| Mutex::new(HashMap::new()));
    {
        let verified = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if verified
            .get(&key)
            .is_some_and(|full_cuda| *full_cuda || !require_cuda)
        {
            return Ok(());
        }
    }
    verify_runtime_manifest(NATIVE_MANIFEST, runtime, cuda_dirs, require_cuda)?;
    let mut verified = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let entry = verified.entry(key).or_insert(false);
    *entry |= require_cuda;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(bytes: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        format!("{:x}", hasher.finalize())
    }

    fn manifest(runtime_group: &str, runtime_bytes: &[u8], cuda_bytes: &[u8]) -> String {
        let runtime_role = if runtime_group == "onnxruntime_gpu" {
            "onnxruntime.gpu"
        } else {
            "onnxruntime.cpu"
        };
        format!(
            "version = 1\n\
             [[library]]\n\
             role = \"{runtime_role}\"\n\
             group = \"{runtime_group}\"\n\
             file = \"libonnxruntime.so.1.23.2\"\n\
             origin = \"test/runtime\"\n\
             size = {}\n\
             sha256 = \"{}\"\n\
             purpose = \"test\"\n\
             [[library]]\n\
             role = \"onnxruntime.gpu.providers_cuda\"\n\
             group = \"onnxruntime_gpu_provider\"\n\
             file = \"libonnxruntime_providers_cuda.so\"\n\
             origin = \"test/provider\"\n\
             size = 8\n\
             sha256 = \"{}\"\n\
             purpose = \"test\"\n\
             [[library]]\n\
             role = \"cuda.cudnn.libcudnn\"\n\
             group = \"cuda\"\n\
             file = \"libcudnn.so.9\"\n\
             origin = \"test/libcudnn.so.9\"\n\
             size = {}\n\
             sha256 = \"{}\"\n\
             purpose = \"test\"\n",
            runtime_bytes.len(),
            digest(runtime_bytes),
            digest(b"provider"),
            cuda_bytes.len(),
            digest(cuda_bytes)
        )
    }

    #[test]
    fn verifies_matching_gpu_runtime_and_cuda_libraries() {
        let dir = tempfile::tempdir().unwrap();
        let runtime_dir = dir.path().join("capi");
        let cuda_dir = dir.path().join("cuda");
        std::fs::create_dir_all(&runtime_dir).unwrap();
        std::fs::create_dir_all(&cuda_dir).unwrap();
        let runtime = runtime_dir.join("libonnxruntime.so.1.23.2");
        std::fs::write(&runtime, b"runtime-gpu").unwrap();
        std::fs::write(
            runtime_dir.join("libonnxruntime_providers_cuda.so"),
            b"provider",
        )
        .unwrap();
        std::fs::write(cuda_dir.join("libcudnn.so.9"), b"cudnn").unwrap();
        let roles = verify_runtime_manifest(
            &manifest("onnxruntime_gpu", b"runtime-gpu", b"cudnn"),
            &runtime,
            &[cuda_dir],
            true,
        )
        .unwrap();
        assert_eq!(
            roles,
            vec![
                "onnxruntime.gpu",
                "onnxruntime.gpu.providers_cuda",
                "cuda.cudnn.libcudnn"
            ]
        );
    }

    #[test]
    fn rejects_tampered_runtime_and_cuda_library() {
        let dir = tempfile::tempdir().unwrap();
        let runtime_dir = dir.path().join("capi");
        let cuda_dir = dir.path().join("cuda");
        std::fs::create_dir_all(&runtime_dir).unwrap();
        std::fs::create_dir_all(&cuda_dir).unwrap();
        let runtime = runtime_dir.join("libonnxruntime.so.1.23.2");
        std::fs::write(&runtime, b"runtime-gpu").unwrap();
        std::fs::write(
            runtime_dir.join("libonnxruntime_providers_cuda.so"),
            b"provider",
        )
        .unwrap();
        let cudnn = cuda_dir.join("libcudnn.so.9");
        std::fs::write(&cudnn, b"cudnn").unwrap();
        let text = manifest("onnxruntime_gpu", b"runtime-gpu", b"cudnn");

        std::fs::write(&cudnn, b"cudnX").unwrap();
        let error = verify_runtime_manifest(&text, &runtime, std::slice::from_ref(&cuda_dir), true)
            .unwrap_err()
            .to_string();
        assert!(error.contains("SHA-256 non conforme"), "{error}");

        std::fs::write(&cudnn, b"cudnn").unwrap();
        std::fs::write(&runtime, b"runtime-bad").unwrap();
        let error = verify_runtime_manifest(&text, &runtime, &[cuda_dir], true)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("taille non conforme") || error.contains("SHA-256 non conforme"),
            "{error}"
        );
    }

    #[test]
    fn rejects_missing_cuda_library_and_cpu_runtime_for_cuda() {
        let dir = tempfile::tempdir().unwrap();
        let runtime_dir = dir.path().join("capi");
        std::fs::create_dir_all(&runtime_dir).unwrap();
        let runtime = runtime_dir.join("libonnxruntime.so.1.23.2");
        std::fs::write(&runtime, b"runtime-gpu").unwrap();
        std::fs::write(
            runtime_dir.join("libonnxruntime_providers_cuda.so"),
            b"provider",
        )
        .unwrap();
        let text = manifest("onnxruntime_gpu", b"runtime-gpu", b"cudnn");
        let error = verify_runtime_manifest(&text, &runtime, &[], true)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("bibliothèque CUDA requise absente"),
            "{error}"
        );

        let cpu_text = manifest("onnxruntime_cpu", b"runtime-cpu", b"cudnn");
        std::fs::write(&runtime, b"runtime-cpu").unwrap();
        let error = verify_runtime_manifest(&cpu_text, &runtime, &[], true)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("ne peut pas être utilisé avec CUDA"),
            "{error}"
        );
        let roles = verify_runtime_manifest(&cpu_text, &runtime, &[], false).unwrap();
        assert_eq!(roles, vec!["onnxruntime.cpu"]);
    }

    #[test]
    fn rejects_manifest_with_invalid_metadata() {
        let invalid_group = manifest("onnxruntime_gpu", b"runtime-gpu", b"cudnn")
            .replace("group = \"cuda\"", "group = \"inconnu\"");
        let error = parse_manifest(&invalid_group).unwrap_err().to_string();
        assert!(error.contains("groupe inconnu"), "{error}");

        let empty_origin = manifest("onnxruntime_cpu", b"runtime-cpu", b"cudnn")
            .replace("origin = \"test/runtime\"", "origin = \"\"");
        let error = parse_manifest(&empty_origin).unwrap_err().to_string();
        assert!(error.contains("provenance ou usage vide"), "{error}");

        let duplicate = format!(
            "{}\n{}",
            manifest("onnxruntime_cpu", b"runtime-cpu", b"cudnn"),
            manifest("onnxruntime_cpu", b"runtime-cpu", b"cudnn")
                .lines()
                .skip(1)
                .collect::<Vec<_>>()
                .join("\n")
        );
        let error = parse_manifest(&duplicate).unwrap_err().to_string();
        assert!(error.contains("rôle dupliqué"), "{error}");
    }

    #[test]
    fn embedded_manifest_is_valid() {
        let parsed = parse_manifest(NATIVE_MANIFEST).unwrap();
        assert!(parsed
            .libraries
            .iter()
            .any(|l| l.group == "onnxruntime_gpu"));
        assert!(parsed
            .libraries
            .iter()
            .any(|l| l.group == "onnxruntime_gpu_provider"));
        assert!(parsed.libraries.iter().any(|l| l.group == "cuda"));
        assert!(parsed
            .libraries
            .iter()
            .any(|l| l.group == "onnxruntime_cpu"));
    }
}
