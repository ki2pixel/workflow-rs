# Vue d'ensemble du pipeline

**TL;DR** : Le pipeline transforme une archive vidéo brute en projet EffectCraft prêt à monter (`<stem>_9x16.ecproj`), doublé d'un projet assisté (`<stem>_9x16_assist.ecproj`) produit par le post-traitement A5/A6/A7, puis vérifiable en lecture seule par le QA (`qa.json`).

## Chaîne de traitement complète

```mermaid
flowchart LR
    W["Webhook R2 / Dropbox"] -->|"workflow-ingest"| D["runtime/downloads/"]
    D --> S1["STEP1: Extraction & 1920x1080"]
    S1 --> S2["STEP2: Scènes TransNetV2 (CUDA)"]
    S2 --> S3["STEP3: Audio YAMNet+ECAPA (Coral)"]
    S3 --> S4["STEP4: Tracking BlazeFace/FaceMesh (Coral)"]
    S4 --> S5["STEP5: Réduction JSON"]
    S5 --> S6["STEP6: Index _ae.json"]
    S6 --> S7["STEP7: Archive SHA-256 & /mnt/cache"]
    S7 --> S8["STEP8: EffectCraft headless"]
    S8 --> P["Post A5/A6/A7 (_assist.ecproj)"]
    P --> E["Export humain (.mp4)"]
    E --> QA["QA read-only (qa.json)"]

    S1 -. "SDM / LPHDF (direct = true)" .-> S7
    S7 -. "LPHDF : CSV archivé seul" .-> End["Fin (pas de .ecproj)"]
```

## Carte des étapes et des artefacts

> **Convention** : dans les fiches ci-dessous, `docs/` sans préfixe désigne le dossier d'artefacts d'un projet analysé (`<projet>/docs/`), pas le répertoire de documentation du dépôt.

| # | Fiche | Crate / module | Matériel | Entrée principale | Sortie principale |
| --- | --- | --- | --- | --- | --- |
| 01 | `docs/pipeline/01-step1-extraction.md` | `workflow-steps::step1` | GPU NVENC (repli CPU) | Archive `.zip`/`.rar`/`.tar` | `<projet>/docs/*.mp4` (1920×1080, 25 fps, progressif) |
| 02 | `docs/pipeline/02-step2-scenes.md` | `workflow-steps::step2` | CUDA (`ort`) + verrou | Vidéo MP4/MOV | `<stem>.csv` (`\r\n`) |
| 03 | `docs/pipeline/03-step3-audio.md` | `workflow-steps::step3` | Coral Edge TPU + CPU ONNX + verrou | Vidéo avec audio | `<stem>_audio.json` |
| 04 | `docs/pipeline/04-step4-tracking.md` | `workflow-steps::step4` | Coral Edge TPU + verrou | Vidéo + `.csv` + `_audio.json` | `<stem>.json` (tracking brut) |
| 05 | `docs/pipeline/05-step5-reduction.md` | `workflow-steps::step5` | CPU | `_audio.json`, `<stem>.json` | `_audio.json` réduit, `<stem>_tracking.json` |
| 06 | `docs/pipeline/06-step6-ae.md` | `workflow-steps::step6` | CPU | `_tracking.json`, `_audio.json`, `.csv` | `<stem>_ae.json` |
| 07 | `docs/pipeline/07-step7-finalisation.md` | `workflow-steps::step7` | Disque / I/O | `runtime/projets_extraits/` | `runtime/archives/`, `/mnt/cache/<projet>/`, manifeste STEP7 |
| 08 | `docs/pipeline/08-step8-effectcraft.md` | `workflow-steps::step8` | `effectcraft-cli` headless | Manifeste STEP7 (ou `--folder`) | `projets/<stem>_9x16.ecproj` (brut) |
| 09 | `docs/pipeline/09-post-step8.md` | `workflow-steps::post`, `template` | CPU + OCR CUDA optionnel (`a2_ocr_device = "cuda"`) | `<stem>_9x16.ecproj` + `docs/` + missions email | `<stem>_9x16_assist.ecproj`, `docs/post/...`, `<stem>_mission.json` |
| 10 | `docs/pipeline/10-qa.md` | `workflow-steps::qa` | CPU (`ort` PP-OCRv6, YuNet, DINOv2) | Export humain `.mp4` (+ `.ecproj`) | `<out>/qa.json` (read-only) |

## Familles à bypass direct (`steps.step8.post.direct = true`)

Quand `steps.step8.post.direct = true` et que la vidéo respecte le profil 1920×1080 / 25 fps / H.264 :

- **`template_prefixes`** (`M6 - SDM - `, `SDM - `) : STEP2–STEP6 sont sautées ; STEP7 synthétise un `_scenes.csv` mono-segment ; STEP8 et A6 produisent le brut et le `_assist.ecproj` sans passer par le panel `MediaSolution.jsx`.
- **`archive_only_prefixes`** (`W9 - LPHDF`) : STEP2–STEP6 sont sautées ; STEP7 archive le CSV mono-segment ; STEP8 ignore la vidéo par son nom (aucun `.ecproj` produit, même hors profil).
- **Mission email SDM** (`mission_template = true`, D-080, D-090) : une mission unique du lot demandant exclusivement `sdm.png` déclenche le template SDM/A6 même sans préfixe dans le nom.

## Invariants transverses

1. **Verrou matériel** : `hardware.lock_path` (`flock`, défaut `$XDG_RUNTIME_DIR/workflow-rs-hw.lock` ou `/run/user/$UID/workflow-rs-hw.lock`) protège l'accès exclusif au GPU/Coral pour les étapes matérielles (`HardwareLock`).
2. **Écritures atomiques** : tous les artefacts JSON et manifestes passent par temporaire voisin + `sync_all` + `rename`.
3. **Ordre des clés et arrondis** : `serde_json` (`preserve_order`) et `workflow_schema::round` garantissent la compatibilité stricte avec After Effects et les fixtures de parité.
4. **Non-destruction du brut** : STEP8 écrit `<stem>_9x16.ecproj` ; le post-traitement écrit un second `<stem>_9x16_assist.ecproj` ; le QA écrit uniquement sous `--out`.
5. **Aucun fallback Python** : les huit étapes, le post-traitement et le QA s'exécutent intégralement en Rust.

## Comment lire la doc du dépôt

- Besoin du fonctionnement **actuel** : reste dans `docs/pipeline/`.
- Besoin des **mesures historiques** de parité, latence ou VRAM : ouvre la fiche `docs/lots/LOT-*.md` liée en bas de chaque étape.
- Besoin des **écarts assumés** avec l'ancien pipeline Python : consulte `parity/DRIFT.md`.
