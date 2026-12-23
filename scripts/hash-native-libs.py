#!/usr/bin/env python3
"""Génère le manifeste SHA-256 des bibliothèques natives ONNX/CUDA/cuDNN.

Le manifeste versionné `assets/models/native/manifest.toml` ne contient que
des métadonnées et des empreintes : les binaires restent locaux (`vendor/` et
venv TransNet). Relancer ce script après toute mise à jour du runtime ONNX
Runtime GPU, des paquets `nvidia/*` ou du runtime CPU de repli.

Exemple :
    python3 scripts/hash-native-libs.py --check
    python3 scripts/hash-native-libs.py --write
"""
from __future__ import annotations

import argparse
import hashlib
import json
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_CONFIG = ROOT / "config" / "config.toml"
DEFAULT_OUTPUT = ROOT / "assets" / "models" / "native" / "manifest.toml"

HEADER = """# Manifeste des bibliothèques natives ONNX Runtime / CUDA / cuDNN.
# Les binaires restent locaux (vendor/ ou runtime machine) ; ce manifeste est
# versionné et vérifié avant chargement par vision::native_runtime.
# Les hashs couvrent le runtime GPU 1.23.2 et les paquets nvidia du venv TransNet
# (D-087), ainsi que le runtime CPU vendor/libonnxruntime.so.1.23.2.

version = 1
"""

PROVIDER_PURPOSES = {
    "shared": "Provider ONNX Runtime partagé",
    "cuda": "Provider ONNX Runtime CUDA",
    "tensorrt": "Provider ONNX Runtime TensorRT (chargé avec le runtime GPU)",
}


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def toml_string(value: str) -> str:
    return json.dumps(value, ensure_ascii=False)


def site_packages_of(path: Path) -> Path | None:
    for ancestor in path.resolve().parents:
        if ancestor.name == "site-packages":
            return ancestor
    return None


def origin_of(path: Path, site_packages: Path | None) -> str:
    resolved = path.resolve()
    try:
        return resolved.relative_to(ROOT).as_posix()
    except ValueError:
        pass
    if site_packages is not None:
        try:
            return resolved.relative_to(site_packages).as_posix()
        except ValueError:
            pass
    return resolved.as_posix()


def library_entry(
    role: str,
    group: str,
    path: Path,
    origin: str,
    purpose: str,
) -> dict[str, object]:
    if not path.is_file():
        raise SystemExit(f"bibliothèque native absente: {path}")
    return {
        "role": role,
        "group": group,
        "file": path.name,
        "origin": origin,
        "size": path.stat().st_size,
        "sha256": sha256_file(path),
        "purpose": purpose,
    }


def unique_configured(paths: list[Path], label: str) -> Path | None:
    resolved: dict[Path, Path] = {}
    for path in paths:
        canonical = path.resolve()
        resolved.setdefault(canonical, path)
    if len(resolved) > 1:
        values = ", ".join(str(path) for path in resolved)
        raise SystemExit(f"plusieurs runtimes {label} configurés: {values}")
    return next(iter(resolved.values())) if resolved else None


def build_entries(config_path: Path) -> list[dict[str, object]]:
    with config_path.open("rb") as handle:
        config = tomllib.load(handle)
    steps = config.get("steps", {})
    step2 = steps.get("step2", {})
    step3 = steps.get("step3", {})
    post = steps.get("step8", {}).get("post", {})

    def non_empty(value: object) -> Path | None:
        if not value:
            return None
        return Path(str(value))

    gpu_paths = [path for path in [non_empty(step2.get("onnxruntime"))] if path]
    if post.get("a2_ocr"):
        ocr_gpu = non_empty(post.get("a2_ocr_onnxruntime"))
        if ocr_gpu:
            gpu_paths.append(ocr_gpu)
    gpu_runtime = unique_configured(gpu_paths, "GPU")

    cpu_paths = [path for path in [non_empty(step3.get("onnxruntime"))] if path]
    if post.get("a2_ocr"):
        ocr_cpu = non_empty(post.get("a2_ocr_cpu_onnxruntime"))
        if ocr_cpu:
            cpu_paths.append(ocr_cpu)
    cpu_runtime = unique_configured(cpu_paths, "CPU")

    entries: list[dict[str, object]] = []
    if cpu_runtime is not None:
        entries.append(
            library_entry(
                "onnxruntime.cpu",
                "onnxruntime_cpu",
                cpu_runtime,
                origin_of(cpu_runtime, None),
                "ONNX Runtime CPU 1.23.2 (ECAPA, QA, repli OCR A2)",
            )
        )
    if gpu_runtime is not None:
        site_packages = site_packages_of(gpu_runtime)
        entries.append(
            library_entry(
                "onnxruntime.gpu",
                "onnxruntime_gpu",
                gpu_runtime,
                origin_of(gpu_runtime, site_packages),
                "ONNX Runtime GPU 1.23.2 (STEP2 TransNetV2, OCR A2 CUDA)",
            )
        )
        provider_dir = gpu_runtime.parent
        providers = sorted(
            path
            for path in provider_dir.iterdir()
            if path.is_file()
            and path.name.startswith("libonnxruntime_providers_")
            and ".so" in path.name
        )
        for provider in providers:
            suffix = provider.name.removeprefix("libonnxruntime_providers_")
            suffix = suffix.split(".so", 1)[0]
            entries.append(
                library_entry(
                    f"onnxruntime.gpu.providers_{suffix}",
                    "onnxruntime_gpu_provider",
                    provider,
                    origin_of(provider, site_packages),
                    PROVIDER_PURPOSES.get(
                        suffix, f"Provider ONNX Runtime {suffix}"
                    ),
                )
            )
        if site_packages is None:
            raise SystemExit(
                f"site-packages introuvable pour le runtime GPU: {gpu_runtime}"
            )
        nvidia_root = site_packages / "nvidia"
        if not nvidia_root.is_dir():
            raise SystemExit(f"répertoire nvidia absent: {nvidia_root}")
        for package_dir in sorted(nvidia_root.iterdir()):
            lib_dir = package_dir / "lib"
            if not package_dir.is_dir() or not lib_dir.is_dir():
                continue
            for library in sorted(lib_dir.iterdir()):
                if not library.is_file() or ".so" not in library.name:
                    continue
                stem = library.name.split(".so", 1)[0]
                entries.append(
                    library_entry(
                        f"cuda.{package_dir.name}.{stem}",
                        "cuda",
                        library,
                        origin_of(library, site_packages),
                        f"Bibliothèque CUDA/cuDNN {package_dir.name}",
                    )
                )
    if not entries:
        raise SystemExit("aucun runtime ONNX configuré dans le TOML")
    roles = [entry["role"] for entry in entries]
    if len(roles) != len(set(roles)):
        raise SystemExit("rôles dupliqués dans le manifeste généré")
    return entries


def render(entries: list[dict[str, object]]) -> str:
    lines = [HEADER]
    for entry in entries:
        lines.extend(
            [
                "[[library]]",
                f"role = {toml_string(str(entry['role']))}",
                f"group = {toml_string(str(entry['group']))}",
                f"file = {toml_string(str(entry['file']))}",
                f"origin = {toml_string(str(entry['origin']))}",
                f"size = {entry['size']}",
                f"sha256 = {toml_string(str(entry['sha256']))}",
                f"purpose = {toml_string(str(entry['purpose']))}",
                "",
            ]
        )
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--config", type=Path, default=DEFAULT_CONFIG)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    group = parser.add_mutually_exclusive_group()
    group.add_argument(
        "--write",
        action="store_true",
        help="écrit le manifeste (défaut)",
    )
    group.add_argument(
        "--check",
        action="store_true",
        help="échoue si le manifeste écrit diffère du manifeste généré",
    )
    args = parser.parse_args()
    entries = build_entries(args.config)
    text = render(entries)
    if args.check:
        if not args.output.is_file():
            print(f"manifeste natif absent: {args.output}", file=sys.stderr)
            return 1
        if args.output.read_text(encoding="utf-8") != text:
            print(
                f"manifeste natif obsolète: {args.output} "
                "(relancer scripts/hash-native-libs.py --write)",
                file=sys.stderr,
            )
            return 1
        print(
            f"manifeste natif à jour: {args.output} "
            f"({len(entries)} bibliothèques vérifiées)"
        )
        return 0
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(text, encoding="utf-8")
    print(
        f"manifeste natif écrit: {args.output} "
        f"({len(entries)} bibliothèques)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
