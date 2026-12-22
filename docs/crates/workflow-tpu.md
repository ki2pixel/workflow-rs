# `workflow-tpu` — Pont Coral Edge TPU et verrouillage

**TL;DR** : `workflow-tpu` charge dynamiquement `libtensorflowlite_c.so` et `libedgetpu.so.1` via FFI (`#![deny(unsafe_op_in_unsafe_fn)]`), vérifie la signature `edgetpu-custom-op` avant toute inférence, et s'appuie sur `HardwareLock` (`/tmp/workflow-rs-hw.lock`) pour interdire tout accès concurrent à `/dev/apex_0`.

## Le problème matériel

Le Google Coral Edge TPU ne dispose que d'une SRAM restreinte et ne tolère pas le partage concurrent entre processus : deux étapes simultanées sur `/dev/apex_0` provoquent évictions PCIe ou erreurs pilote Gasket. `workflow-tpu` isole la couche FFI derrière des invariants stricts et une sérialisation inter-processus (`flock`).

## Organisation interne

| Fichier (`crates/workflow-tpu/src/`) | Responsabilité |
| --- | --- |
| `lib.rs` | Exports publics, constante `EDGETPU_SIGNATURE` (`b"edgetpu-custom-op"`), `#![deny(unsafe_op_in_unsafe_fn)]` |
| `ffi.rs` | Chargement dynamique de `libtensorflowlite_c.so` et `libedgetpu.so.1` |
| `session.rs` | `Session`, `TensorSpec`, `verify_edgetpu_model` (refuse un modèle non compilé si TPU requis) |
| `error.rs` | `TpuError` (erreurs nommées d'I/O, de taille de tenseur, de délégation) |
| `bin/spike.rs` | Binaire de validation `workflow-tpu-spike` (latence, quantification, empreinte des sorties) |

## Verrou matériel (`workflow-core::lock::HardwareLock`)

- Emplacement en production : `hardware.lock_path = "/tmp/workflow-rs-hw.lock"`.
- Sémantique : verrou exclusif `flock` via `fs2`, libéré automatiquement dans `Drop`.
- Diagnostic : le détenteur inscrit son PID dans le fichier (après acquisition exclusive, avec `sync_all`) pour inspection manuelle (`cat`, `fuser`).
- Consommateurs : STEP2 (GPU CUDA), STEP3 (Coral), STEP4 (Coral) et OCR CUDA en post-STEP8 (D-087).

## Dépendances locales (non versionnées)

- `vendor/libtensorflowlite_c.so` — compilé par `scripts/build-tflite-c.sh`.
- `vendor/libedgetpu.so.1` — copie locale du paquet Coral (ou chemin système passé via `--edgetpu`).
- `/dev/apex_0` — périphérique Coral accessible par l'utilisateur exécutant le pipeline.

## Commande de diagnostic (spike)

```sh
cargo run -p workflow-tpu --bin workflow-tpu-spike -- \
  --model assets/models/step4/blazeface_front_quantized_edgetpu.tflite \
  --edgetpu /home/kidpixel/workflow-rs/vendor/libedgetpu.so.1 \
  --iterations 1000
```

Le binaire vérifie la signature `edgetpu-custom-op`, exécute les itérations et affiche dimensions, quantification, latence et empreinte des sorties.

## Limites

- Le délégué Edge TPU est ouvert par modèle dans STEP4 (au lieu d'un délégué partagé Python), sans différence de sortie mesurée (`docs/lots/LOT-3-STEP4.md`).
- STEP3 et STEP4 ne sont compilés que sous `#[cfg(unix)]`.

## Références

- Étapes consommatrices : `docs/pipeline/03-step3-audio.md`, `docs/pipeline/04-step4-tracking.md`
- Modèles et empreintes : `assets/models/manifest.toml`
- Verrouillage : `crates/workflow-core/src/lock.rs`, D-012 (`parity/DRIFT.md`)
