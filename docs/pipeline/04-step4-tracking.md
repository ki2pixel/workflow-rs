# STEP4 — Tracking facial et objets (Coral Edge TPU)

**TL;DR** : STEP4 décode la vidéo via FFmpeg avec un pipeline borné, enchaîne BlazeFace, FaceMesh (co-compilés Coral), blendshapes ARKit (CPU + filtre One-Euro) et EfficientDet (Coral) en hystérésis, croise avec l'audio et les scènes, puis écrit `<stem>.json` en streaming atomique.

## Rôle et invariants

1. **Décodage recouvert** : thread producteur FFmpeg `rgb24` borné à 3 trames à la résolution source (`decode_width = 0`, `decode_height = 0` par défaut), sans `-r` forcé : `-fps_mode passthrough` émet chaque frame décodée une seule fois, y compris sur source VFR. `stderr` est drainé dans un thread dédié et joint au message d'échec FFmpeg.
2. **Détection visage** : BlazeFace `128×128` (896 ancres, NMS `score > 0.7`, `IoU <= 0.3`, même sémantique d'égalité que `numpy.argsort()[::-1]`).
3. **Maillage & blendshapes** : crop affine `192×192` depuis les yeux → FaceMesh 468 points (co-compilé avec BlazeFace sur Edge TPU) → blendshapes (136 indices + iris, CPU) → sigmoïde float32 → filtre One-Euro float64 sur les 52 dimensions ARKit (mis à jour uniquement sur les frames avec visage). La quantification d'entrée `TFLITE_INT8` normalise d'abord les pixels en `[-1, 1]` puis applique `scale`/`zero_point` ; les dimensions d'image nulles sont neutralisées sans panique.
4. **Détection d'objets** : EfficientDet `300×300` (`INTER_NEAREST`, score `>= 0.3`, max 5 objets), activé après `object_min_missing` (25) frames sans visage et réinitialisé après `face_reset_frames` (1) frame avec visage.
5. **Suivi** : appariement glouton global de toutes les paires détection/objet par distance croissante (seuil 100 px), IDs `obj_N`, désenregistrement après 10 frames manquées, sortie triée par `centroid_x`. Une détection dont le premier voisin est déjà pris peut donc récupérer le second objet disponible au lieu de fragmenter les IDs.
6. **Parole et parité `mouthOpen` (D-092)** : `<stem>.csv` et `<stem>_audio.json` sont requis à côté de chaque vidéo pour enrichir `is_speaking`, `speaking_confidence`, `speaking_method` et `speaking_sources` (sauf `--allow-partial-speaking` pour test). Le schéma exporté `ARKIT_52_BLENDSHAPE_NAMES` ne contient pas `mouthOpen` : `mouth_activity` conserve la formule historique `(mouthShrugUpper + mouthShrugLower) / 3` (terme `mouthOpen` nul dans la fixture `face_pan.json`), sans lire de clé inexistante.
7. **Écriture streaming atomique** : écriture dans un temporaire voisin unique (`fsutil::create_hidden_temp`) puis `rename` et synchronisation du parent (`fsutil::publish`). Le champ `metadata.total_frames_processed` n'est plus figé sur `nb_frames` : sa largeur est réservée à l'ouverture puis complétée avec le nombre réel de frames décodées avant publication.
8. **Verrou et délégués** : prend `hardware.lock_path`. Chaque modèle TPU ouvre son propre délégué Edge TPU (les sorties mesurées restent identiques au partage de délégué Python).
9. **Unix uniquement** : `step4` n'est compilé que sous `#[cfg(unix)]`. Ignore les `.mov` préservés et les vidéos bypassées SDM/LPHDF.

## Entrées et sorties

| Sens | Chemin | Détails |
| --- | --- | --- |
| Entrées | Vidéo + `<stem>.csv` + `<stem>_audio.json` | Sous `--input-dir` (scan récursif) |
| Modèles | `paths.models/step4/` | `blazeface_front_quantized_edgetpu.tflite`, `facemesh_quantized_edgetpu.tflite`, `face_blendshapes.tflite`, `detect_edgetpu.tflite` (+ variantes CPU) |
| Bibliothèques | `vendor/` | `libtensorflowlite_c.so`, `libedgetpu.so.1` |
| Sortie | `<stem>.json` | Tracking brut (entré ensuite dans STEP5) |
| Logs | `runtime/logs/step4/tpu_tracking_<timestamp>.log` | Surchargeable par `--logs-dir` |

## Configuration TOML (`[steps.step4]`)

Clés principales : `device = "tpu"`, `cocompiled = true`, `object_detection = true`, `object_min_missing = 25`, `face_reset_frames = 1`, `object_score_threshold = 0.3`, `object_max = 5`, `blendshapes_profile = "full"`, `blendshapes_export = ["jawOpen"]`, `blendshapes_include_tongue = false`, `jaw_open_threshold = 0.08`, `decode_width = 0`, `decode_height = 0`, `tflite`, `edgetpu`.

Les champs `enabled`, `fast`, `object_detector` (chaîne de rôle) restent acceptés par compatibilité TOML mais sont pilotés en Rust par `object_detection`, `object_min_missing` et `object_detector_path`.

## Commandes

```sh
# Nominal (Coral Edge TPU)
./target/release/workflow-cli step4 track --input-dir /tmp/projet/docs --device tpu

# Test CPU sans objets ni dépendances speaking
./target/release/workflow-cli step4 track \
  --input-dir /tmp/step4-cpu \
  --device cpu \
  --no-object-detection \
  --allow-partial-speaking
```

Options utiles : `--object-min-missing`, `--face-reset-frames`, `--decode-width`, `--decode-height`, `--logs-dir`, `--tflite`, `--edgetpu`, `--allow-partial-speaking`.

## Limites connues

- `--device cpu` est un chemin de test explicite (poids quantifiés différents), jamais un repli de production.
- Les 468 landmarks ne sont pas exportés dans le JSON de production (même contrat que Python).
- Les options Python `--ndjson`, le profiling et l'export verbeux des landmarks ne sont pas repris.

## Références

- Code : `crates/workflow-steps/src/step4/{mod,engine,face,filter,image,json,object,speaking,tracking}.rs`
- Orchestration Edge TPU : `docs/crates/workflow-tpu.md`
- Bilan de lot, parité à `1e-6` et RSS : `docs/lots/LOT-3-STEP4.md`
- Quirks : D-004 (`parity/DRIFT.md`)
