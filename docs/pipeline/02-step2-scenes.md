# STEP2 — Détection de scènes (TransNetV2)

**TL;DR** : STEP2 décode chaque vidéo en flux `rawvideo` `48×27` à 25 fps via FFmpeg, exécute `transnetv2.onnx` sur CUDA (`ort` 2.0) par fenêtres glissantes de 100 trames, et écrit `<stem>.csv` en `\r\n` à côté de chaque vidéo.

## Rôle et invariants

- **Décodage streaming** : `WindowStream` ne garde qu'environ 150 trames en mémoire (`fps=25,scale=48:27:flags=bilinear`, `rgb24`).
- **Fenêtrage TransNetV2** : fenêtre 100, pas 50, padding global 25, avec invariant validé `stride == window - 2 * padding`. Seule la tranche centrale `[25, 75)` subit la sigmoïde unique et alimente `predictions_to_scenes` (coupure si `probabilité > 0.5`).
- **Erreurs d’inférence** : si le moteur s’arrête ou qu’un envoi de lot échoue, le thread d’inférence est joint, la file de résultats est vidée et l’erreur réelle (CUDA/OOM…) remonte ; `ffmpeg` est arrêté et son `stderr` est drainé avant le retour.
- **Format CSV contractuel** : fins de ligne `\r\n`, en-tête `No,Timecode In,Timecode Out,Frame In,Frame Out`, segments inclusifs ; écriture atomique durable via `workflow_core::fsutil::write_atomic` (`sync_all` + `rename` + fsync parent).
- **Avertissement FPS** : un média non conforme déclenche un avertissement qui renvoie vers `workflow-cli step1 normalize-only` (aucun script Python).
- **Verrou matériel** : acquiert `hardware.lock_path` avant de charger le modèle ONNX.
- **Mode CPU explicite** : `device = "cpu"` utilise le même code pour tests/dépannage ; **jamais** de repli silencieux si CUDA échoue.
- **Bypass direct** : si `steps.step8.post.direct = true`, les vidéos des familles SDM / LPHDF au profil 1920×1080 / 25 fps / H.264 sont ignorées.
- **Idempotence** : les CSV existants sont ignorés sauf avec `--force` ; les `.mov` préservés (`m6+.mov` ou couche alpha) sont ignorés.

## Entrées et sorties

| Sens | Chemin | Détails |
| --- | --- | --- |
| Entrée | `--input-dir` (en prod : `runtime/projets_extraits/`) | Scan récursif des vidéos |
| Modèle | `paths.models/step2/transnetv2.onnx` | Tenseur entrée `uint8 [8,100,27,48,3]`, sortie `transition_probabilities [8,100,1]` |
| Sortie | `<vidéo_sans_ext>.csv` | Écrit à côté de chaque vidéo |
| Logs | `runtime/logs/step2/transnet_pytorch_*.log` | Inclut `CONFIG_EFFECTIVE` et progression sur stdout |

## Configuration TOML (`[steps.step2]`)

```toml
[steps.step2]
cudnn_algo_search = true
batch_size = 8
window = 100
stride = 50
padding = 25
threshold = 0.5
device = "cuda"
model = "step2/transnetv2.onnx"
onnxruntime = "/mnt/venv_ext4/transnet_cv5_env/lib/python3.11/site-packages/onnxruntime/capi/libonnxruntime.so.1.23.2"
cuda_lib_dirs = []
auto_cuda_libs = true
ffmpeg = "ffmpeg"
ffprobe = "ffprobe"
ffmpeg_threads = 0
use_tf32 = false
```

Avec `auto_cuda_libs = true`, les répertoires `nvidia/*/lib` voisins du `site-packages` Python sont découverts et préchargés une seule fois par processus en `RTLD_GLOBAL` (`dlopen` partagé) avant l'initialisation d'ONNX Runtime. L'initialisation ORT/CUDA est centralisée dans `vision/inference.rs` (`OnceLock` unique, aucun `LD_LIBRARY_PATH` modifié à chaud). Avant tout chargement, `vision::native_runtime` vérifie la taille et le SHA-256 du runtime GPU, de ses providers et des bibliothèques CUDA/cuDNN contre `assets/models/native/manifest.toml` (`config verify-native` pour un contrôle manuel, voir `docs/exploitation/DEPENDANCES-NATIVES.md`).

## Commandes

```sh
# Production / validation release
./target/release/workflow-cli step2 detect --input-dir /tmp/projet/docs --force

# Test CPU sans GPU
./target/release/workflow-cli step2 detect --input-dir /tmp/projet/docs --device cpu --force
```

Options utiles : `--model`, `--onnxruntime`, `--cuda-lib-dir`, `--no-auto-cuda-libs`, `--batch-size`, `--window`, `--stride`, `--padding`, `--threshold`, `--ffmpeg`, `--ffmpeg-threads`.

## Limites connues

- Le préchargement CUDA automatique cible Linux. Sur une installation système standard, renseigner `cuda_lib_dirs`.
- L'absence de `pix_fmt` dans `ffprobe` préserve le `.mov` par précaution (le fallback MediaInfo n'est pas porté).
- Le protocole Windows historique (`docs/lots/STEP2-WINDOWS.md`) n'est pas maintenu (D-022).

## Références

- Code : `crates/workflow-steps/src/step2/{mod,engine,windows}.rs`
- Bilan de lot, parité octet pour octet et VRAM : `docs/lots/LOT-2-STEP2.md`
