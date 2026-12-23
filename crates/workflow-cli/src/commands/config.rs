//! Sous-commande `config` : validation, affichage masqué et vérification des
//! bibliothèques natives.

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use workflow_core::Config;

#[derive(Debug, Args)]
pub(crate) struct ConfigArgs {
    #[command(subcommand)]
    command: ConfigCommand,
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    /// Charge et valide la configuration.
    Check,
    /// Affiche la configuration en JSON, secrets masqués.
    Show,
    /// Vérifie les empreintes SHA-256 des bibliothèques natives ONNX/CUDA.
    VerifyNative,
}

pub(crate) fn run(config: &Config, config_path: &Path, args: ConfigArgs) -> Result<ExitCode> {
    match args.command {
        ConfigCommand::Check => {
            println!("configuration valide: {}", config_path.display());
        }
        ConfigCommand::VerifyNative => {
            verify_native_runtimes(config)?;
        }
        ConfigCommand::Show => {
            let mut value = serde_json::to_value(config)?;
            if let Some(server) = value
                .get_mut("server")
                .and_then(|value| value.as_object_mut())
            {
                for key in ["secret_key", "worker_token"] {
                    let configured = server
                        .get(key)
                        .and_then(|value| value.as_str())
                        .is_some_and(|value| !value.is_empty());
                    if configured {
                        server.insert(key.to_string(), serde_json::json!("***"));
                    }
                }
            }
            println!("{}", serde_json::to_string_pretty(&value)?);
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn verify_native_runtime_path(
    label: &str,
    runtime: &Path,
    require_cuda: bool,
    cuda_dirs: &[PathBuf],
    auto_cuda_libs: bool,
    verified: &mut std::collections::HashMap<(PathBuf, bool), usize>,
) -> Result<()> {
    let key = (
        std::fs::canonicalize(runtime).unwrap_or_else(|_| runtime.to_path_buf()),
        require_cuda,
    );
    if let Some(count) = verified.get(&key) {
        println!(
            "{label}: {} ({count} bibliothèque(s) vérifiée(s), déjà contrôlé)",
            runtime.display()
        );
        return Ok(());
    }
    let roles = workflow_steps::vision::native_runtime::verify_runtime_paths(
        runtime,
        require_cuda,
        cuda_dirs,
        auto_cuda_libs,
    )
    .with_context(|| format!("vérification du runtime {label} {}", runtime.display()))?;
    println!(
        "{label}: {} ({} bibliothèque(s) vérifiée(s))",
        runtime.display(),
        roles.len()
    );
    verified.insert(key, roles.len());
    Ok(())
}

fn verify_native_runtimes(config: &Config) -> Result<()> {
    let mut verified = std::collections::HashMap::new();
    let mut checked = 0usize;
    let step2 = &config.steps.step2;
    if let Some(runtime) = step2
        .onnxruntime
        .as_ref()
        .filter(|path| !path.as_os_str().is_empty())
    {
        let cuda = step2.device.trim().eq_ignore_ascii_case("cuda");
        verify_native_runtime_path(
            "step2.onnxruntime",
            runtime,
            cuda,
            &step2.cuda_lib_dirs,
            step2.auto_cuda_libs,
            &mut verified,
        )?;
        checked += 1;
    }

    let step3 = &config.steps.step3;
    if let Some(runtime) = step3
        .onnxruntime
        .as_ref()
        .filter(|path| !path.as_os_str().is_empty())
    {
        verify_native_runtime_path(
            "step3.onnxruntime",
            runtime,
            false,
            &[],
            false,
            &mut verified,
        )?;
        checked += 1;
    }

    let post = &config.steps.step8.post;
    if post.a2_ocr {
        let cuda = matches!(
            post.a2_ocr_device.trim().to_ascii_lowercase().as_str(),
            "cuda" | "gpu"
        );
        let configured_gpu = post
            .a2_ocr_onnxruntime
            .as_ref()
            .filter(|path| !path.as_os_str().is_empty());
        let configured_cpu = post
            .a2_ocr_cpu_onnxruntime
            .as_ref()
            .filter(|path| !path.as_os_str().is_empty());
        let selected = configured_gpu
            .filter(|path| path.is_file())
            .map(|path| (path, cuda))
            .or_else(|| {
                configured_cpu
                    .filter(|path| path.is_file())
                    .map(|path| (path, false))
            });
        if let Some((runtime, require_cuda)) = selected {
            let cuda_dirs = if require_cuda {
                post.a2_ocr_cuda_lib_dirs.as_slice()
            } else {
                &[]
            };
            verify_native_runtime_path(
                "post.a2_ocr_onnxruntime",
                runtime,
                require_cuda,
                cuda_dirs,
                post.a2_ocr_auto_cuda_libs,
                &mut verified,
            )?;
            checked += 1;
        } else {
            println!("post.a2_ocr_onnxruntime: runtime absent (ni GPU ni repli CPU)");
        }
    }

    if checked == 0 {
        println!("aucun runtime natif ONNX configuré");
    }
    Ok(())
}
