# `workflow-tpu` — Pont Coral Edge TPU et verrouillage

**TL;DR** : `workflow-tpu` charge dynamiquement `libtensorflowlite_c.so` et `libedgetpu.so.1` via FFI (`#![deny(unsafe_op_in_unsafe_fn)]`), réutilise les handles par un cache process-global sans `dlclose`, détecte le type Coral PCIe/USB (ou l'impose explicitement), vérifie la signature `edgetpu-custom-op` avant toute inférence, et s'appuie sur `HardwareLock` (`hardware.lock_path`) pour interdire tout accès concurrent à `/dev/apex_0`.

## Le problème matériel

Le Google Coral Edge TPU ne dispose que d'une SRAM restreinte et ne tolère pas le partage concurrent entre processus : deux étapes simultanées sur `/dev/apex_0` provoquent évictions PCIe ou erreurs pilote Gasket. `workflow-tpu` isole la couche FFI derrière des invariants stricts et une sérialisation inter-processus (`flock`).

## Organisation interne

| Fichier (`crates/workflow-tpu/src/`) | Responsabilité |
| --- | --- |
| `lib.rs` | Exports publics (`Session`, `EdgetpuDeviceType`, `EDGETPU_APEX_PCI`, `EDGETPU_APEX_USB`), constante `EDGETPU_SIGNATURE` (`b"edgetpu-custom-op"`), `#![deny(unsafe_op_in_unsafe_fn)]` |
| `ffi.rs` | Types et signatures FFI de `libtensorflowlite_c.so` et `libedgetpu.so.1` (`edgetpu_list_devices`, `edgetpu_create_delegate`, …) |
| `session.rs` | Cache `OnceLock<Mutex<HashMap<PathBuf, &'static Library>>>` sans `dlclose`, résolution de symbole `unsafe`, détection PCIe/USB via `edgetpu_list_devices`, `Session::open`, `Session::open_with_device`, `Session::edgetpu_device_type`, `invoke` sans clone des sorties, `verify_edgetpu_model` |
| `error.rs` | `TpuError` (erreurs nommées d'I/O, de taille de tenseur, de délégation) |
| `bin/spike.rs` | Binaire de validation `workflow-tpu-spike` (latence, quantification, empreinte des sorties, option `--edgetpu-device`) |

## Cycle de vie FFI et choix PCIe/USB

- **Cache de bibliothèques** : un même chemin canonique n'est ouvert qu'une fois par processus ; les handles sont volontairement conservés jusqu'à la sortie du processus (`Box::leak`, aucun `dlclose`). Cela évite un déchargement/rechargement de bibliothèques C++ (TFLite, `libedgetpu`, état du delegate) dont les destructeurs statiques ou l'état matériel ne sont pas garantis.
- **API `unsafe` explicite** : `Library::symbol<T>` est `unsafe fn` ; l'appelant fournit une signature ABI exacte (taille de pointeur vérifiée) et ne peut utiliser le symbole que pendant la vie du handle, garanti statique par le cache.
- **Périphérique Coral** : `Session::open` interroge `edgetpu_list_devices` et sélectionne le premier type valide (`EDGETPU_APEX_PCI` ou `EDGETPU_APEX_USB`), avec repli PCIe si la liste est vide. `Session::open_with_device` permet de forcer un type ; `Session::edgetpu_device_type()` expose le type retenu (ou `None` sur le chemin CPU).
- **Inférence** : `Session::invoke` destructure `self` pour emprunter directement les pointeurs de tenseurs et le tampon de sortie, sans cloner `self.outputs` à chaque appel.

## Verrou matériel (`workflow-core::lock::HardwareLock`)

- Emplacement : `hardware.lock_path` reste prioritaire ; le défaut est `$XDG_RUNTIME_DIR/workflow-rs-hw.lock` (ou `/run/user/$UID/workflow-rs-hw.lock`) pour éviter les nettoyages de `/tmp`.
- Sémantique : verrou exclusif `flock` via `fs2`, libéré automatiquement dans `Drop` ; ouverture sans suivre les liens symboliques (`O_NOFOLLOW`) et contrôle que le chemin pointe toujours sur l'inode verrouillé.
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
  --edgetpu-device auto \
  --iterations 1000
```

`--edgetpu-device` accepte `auto` (défaut, détection par `edgetpu_list_devices`), `pcie`/`pci` ou `usb`. Le binaire vérifie la signature `edgetpu-custom-op`, exécute les itérations et affiche le type de périphérique retenu (`edgetpu_device`), les chemins détectés, dimensions, quantification, latence et empreinte des sorties.

## Limites

- Le délégué Edge TPU est ouvert par modèle dans STEP4 (au lieu d'un délégué partagé Python), sans différence de sortie mesurée (`docs/lots/LOT-3-STEP4.md`).
- Les handles `dlopen` ne sont jamais refermés (choix d'hygiène process-global) ; un processus qui ouvre plusieurs chemins de bibliothèques les conserve jusqu'à sa fin.
- Le choix PCIe/USB est couvert par tests de résolution et exposé dans le spike ; la validation matérielle USB nécessite un Coral USB branché sur la machine cible.
- STEP3 et STEP4 ne sont compilés que sous `#[cfg(unix)]`.

## Références

- Étapes consommatrices : `docs/pipeline/03-step3-audio.md`, `docs/pipeline/04-step4-tracking.md`
- Modèles et empreintes : `assets/models/manifest.toml`
- Bibliothèques ONNX/CUDA : `assets/models/native/manifest.toml`, `docs/exploitation/DEPENDANCES-NATIVES.md`
- Verrouillage : `crates/workflow-core/src/lock.rs`, D-012 (`parity/DRIFT.md`)
