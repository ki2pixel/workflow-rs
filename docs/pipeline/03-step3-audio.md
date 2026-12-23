# STEP3 — Analyse et diarisation audio

**TL;DR** : STEP3 extrait l'audio PCM16 16 kHz mono via FFmpeg en flux, détecte la parole avec YAMNet Split sur **Coral Edge TPU**, calcule les embeddings ECAPA-TDNN via ONNX Runtime CPU, regroupe les locuteurs par AHC (chaîne de plus proches voisins) et écrit `<stem>_audio.json` au FPS réel de la vidéo, de façon atomique.

## Rôle et invariants

1. **VAD YAMNet Split (Coral)** : fenêtres 15 360 échantillons (0,96 s), hop 7 680 (0,48 s), frontend log-mel CPU (400/160, FFT 512, 64 mel), quantification INT8, filtre médian 5, seuil strict `0.2`, hangover `1.0 s`.
2. **Embeddings ECAPA-TDNN (ONNX CPU)** : segments de 3 s centrés sur chaque fenêtre de parole, log-mel `80 × 300`, CMN, batch 32, vecteurs 192D.
3. **Clustering AHC** : distance cosinus, liaison moyenne (`average`), seuil strict `0.32`, chaîne de plus proches voisins en `O(N²)` sur matrice condensée (même linkage que SciPy/fastcluster), puis réassignation des clusters sous `7.0 s` vers le centroïde majeur le plus proche. Le nombre de locuteurs n'est pas plafonné par une clé de configuration : `real_245` produit 6 locuteurs avec la référence legacy.
4. **Écriture atomique et FPS réel** : une seule sonde `ffprobe` lit la présence audio, la durée du format et le `r_frame_rate` du flux vidéo (repli `25.0` s'il manque) ; les frames `1..=total_frames`, `fps` et `timecode_sec` suivent ce FPS réel. Fusion des segments adjacents, écriture dans un temporaire voisin unique puis `rename` et synchronisation du parent.
5. **Extraction en flux** : FFmpeg écrit le PCM16 sur `stdout` par blocs de 64 Kio convertis en `i16` au fil de l'eau, tandis que `stderr` est drainé dans un thread dédié et restitué en cas d'échec ; le succès journalise `<stem>_audio.json` (et non `<stem>.json`).
6. **Verrou et garde TPU** : prend `hardware.lock_path`, exige `require_edgetpu = true` en production et vérifie la signature `edgetpu-custom-op`.
7. **Quirk vidéo sans audio (D-002)** : en l'absence de piste audio, émet `SKIP_NO_AUDIO: <vidéo>`, n'écrit aucun JSON et sort avec le code `0`.
8. **Unix uniquement** : `step3` n'est compilé que sous `#[cfg(unix)]`.
9. **Bypass direct** : ignore les vidéos SDM/LPHDF éligibles quand `steps.step8.post.direct = true`.

## Progression temps réel

STEP3 émet quatre marqueurs parsés de manière monotone par `crates/workflow-server/src/progress.rs` :

| Marqueur | Plage de barre | Moment |
| --- | --- | --- |
| `YAMNET_PROGRESS: <n>/<total> patches (<p>%) - <vidéo>` | `0 → 10 %` | Toutes les 50 fenêtres et sur la dernière |
| `ECAPA_PROGRESS: <n>/<total> embeddings (<p>%) - <vidéo>` | `10 → 95 %` | Par batch ECAPA |
| `INTERNAL_PROGRESS: <frame>/<total> frames (<p>%) - <vidéo>` | `95 → 100 %` (ou `10 → 100 %` sans parole) | Écriture JSON |
| `SKIP_NO_AUDIO: <vidéo>` | skip | Absence de piste audio |

## Entrées et sorties

| Sens | Chemin | Détails |
| --- | --- | --- |
| Entrée | `--input-dir` (en prod : `runtime/projets_extraits/`) | Scan récursif ; ignore `<stem>_audio.json` existant sauf `--force` |
| Modèles | `paths.models/step3/` | `yamnet_split_edgetpu_compiled.tflite`, `yamnet_mel_matrix.npy`, `ecapa_tdnn_speaker_float.onnx` (et `yamnet_split_quantized.tflite` en test CPU) |
| Bibliothèques | `vendor/` | `libtensorflowlite_c.so`, `libedgetpu.so.1`, `libonnxruntime.so.1.23.2` |
| Sortie | `<stem>_audio.json` | Contient `video_filename`, `total_frames`, `fps` (FPS réel de la vidéo), `speaker_stats`, `frames_analysis` |
| Logs | `runtime/logs/step3/` | Surchargeable par `--logs-dir` |

## Configuration TOML (`[steps.step3]`)

Clés principales dans `config/config.toml` : `device = "tpu"`, `yamnet_split = true`, `require_edgetpu = true`, `vad_threshold = 0.2`, `hop_overlap = 0.5`, `median_filter_size = 5`, `hangover_sec = 1.0`, `clustering_threshold = 0.32`, `min_speaker_speech_duration = 7.0`, `ecapa_batch_size = 32`, `tflite`, `edgetpu`, `onnxruntime`.

Les anciennes clés `max_speakers` et `min_cluster_embeddings`, présentes dans le script Python legacy mais sans effet sur l'AHC, ont été retirées du schéma TOML (AUD-BE-30). Le nombre de locuteurs dépend uniquement du seuil de distance et de la réassignation des locuteurs mineurs, conformément aux fixtures de parité.

## Commandes

```sh
# Nominal (Coral Edge TPU)
./target/release/workflow-cli step3 diarize --input-dir /tmp/projet/docs

# Mode test CPU explicite (jamais utilisé en prod)
./target/release/workflow-cli step3 diarize --input-dir /tmp/projet/docs --device cpu --force
```

Options utiles : `--force`, `--yamnet`, `--yamnet-fallback`, `--ecapa`, `--mel-matrix`, `--tflite`, `--edgetpu`, `--onnxruntime`, `--logs-dir`.

## Limites connues

- Le traitement des vidéos est séquentiel.
- Le goulot de temps est ECAPA sur `CPUExecutionProvider` (environ 1,8× plus lent que l'ancien pipeline Python qui utilisait OpenVINO).
- L'AHC utilise une matrice condensée `N(N-1)/2` en `f64` : environ 0,5 Mio pour les 375/378 fenêtres des références 244/245, et environ 215 Mio pour 7 500 fenêtres (une heure de parole). Le coût temps est désormais `O(N²)` au lieu de `O(N³)`.
- Le détail des mesures et de la parité est dans `docs/lots/LOT-4-STEP3.md`.

## Références

- Code : `crates/workflow-steps/src/step3/{mod,yamnet,mel,vad,ecapa,cluster}.rs`
- Orchestration Edge TPU : `docs/crates/workflow-tpu.md`
- Bilan de lot et parité : `docs/lots/LOT-4-STEP3.md`
- Quirks : D-002 (`parity/DRIFT.md`)
