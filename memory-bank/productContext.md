# Contexte produit — workflow-rs

## Objectif

`workflow-rs` est la réécriture Rust du pipeline `workflow_mediapipe`. Il
automatise l'ingestion, l'extraction, l'analyse vidéo/audio, la réduction JSON,
le pré-traitement After Effects, la finalisation et la génération de projets
EffectCraft.

Rust est le seul backend de production. Le dépôt Python legacy est archivé dans
`/home/kidpixel/workflow_mediapipe.zip` puis supprimé du disque (D-086) : les
artefacts Rust restent compatibles avec ses sorties historiques documentées
dans `parity/DRIFT.md`, sans synchronisation inter-backends.

## Périmètre

- **8 étapes** : STEP1 extraction/normalisation, STEP2 transitions, STEP3 audio,
  STEP4 tracking, STEP5 réduction, STEP6 pré-traitement AE, STEP7 finalisation,
  STEP8 Media Solution.
- **Serveur** : orchestrateur axum sur `:5019`, contrat de polling, séquences,
  arrêt, logs, SQLite et verrou isolés.
- **Ingestion** : moniteur webhook, normalisation d'URL, historique SQLite,
  cooldown, téléchargement R2/Dropbox reprenable.
- **Historique** : `workflow-cli history import` (lecture seule) pour restaurer
  une base compatible ; la synchronisation Python ↔ Rust a été retirée (D-086).
- **Pont AE** : `workflow-bridge` pour les cuts CSV et l'analyse de manifeste.
- **Frontend** : copie de `assets/web`, servie par Minijinja.
- **EffectCraft** : STEP8 headless avec `effectcraft-cli`.

## Non-objectifs

- Réécrire le panneau CEP ou les scripts JSX After Effects (D-022).
- Porter les routes Python-only (cache, stats, diagnostics, `/api/audio/*`)
  sans décision explicite (D-015).
- Modifier l'archive legacy `/home/kidpixel/workflow_mediapipe.zip` (D-086).
- Partager les racines avec une autre installation (D-019).
- Reproduire les quirks D-001, D-002, D-004, D-016 sans les documenter.

## Architecture

| Crate | Rôle |
| --- | --- |
| `workflow-core` | Config TOML typée, chemins résolus et dérivés, isolation, missions, verrou matériel. |
| `workflow-schema` | Schémas JSON, arrondis Python. |
| `workflow-steps` | STEP1–STEP8, `template`, post A5/A6/A7, QA read-only, vision, rétention. |
| `workflow-cli` | Entrée opérationnelle des étapes, post, QA, ingestion, rétention, config. |
| `workflow-server` | Orchestrateur axum `:5019`. |
| `workflow-ingest` | Webhook, URL, SQLite, téléchargements, cache des missions email. |
| `workflow-bridge` | Pont JSON After Effects. |
| `workflow-tpu` | FFI TFLite/Edge TPU et spike. |

## Pipeline

1. **STEP1** : scan des archives, extraction sécurisée, assainissement,
   normalisation MP4/H.264/progressif/25 fps, préservation `.mov`, suppression
   de l'archive après succès.
2. **STEP2** : TransNetV2 ONNX Runtime CUDA, fenêtres 100/50/25, CSV de scènes.
3. **STEP3** : YAMNet Split Edge TPU, frontend log-mel CPU, ECAPA-TDNN ONNX CPU,
   AHC, `_audio.json`.
4. **STEP4** : BlazeFace/FaceMesh/EfficientDet, One-Euro, suivi, parole,
   `_tracking.json`.
5. **STEP5** : réduction streaming audio/vidéo, analytics, alignement temporel.
6. **STEP6** : `_ae.json`, index par frame, recommandations de segments.
7. **STEP7** : archivage SHA-256, copie finalisée, manifeste
   `finalized_projects_<ts>.json`.
8. **STEP8** : génération `<video>_9x16.ecproj` via `effectcraft-cli` ; le
   post A5/A6/A7 publie `<video>_9x16_assist.ecproj` et les artefacts
   `post.json`/`review.json`/`audit.json`, sans modifier le brut.

Après l'export humain, `workflow-cli qa run` contrôle le MP4 en lecture seule
et écrit `qa.json` (D-036 → D-049, D-067).

## Intégrations

- **Webhook** : `https://webhook.kidpixel.fr/webhook_proxy.php`.
- **R2 / Dropbox** : téléchargement reprenable, repli R2 → Dropbox.
- **Coral Edge TPU** : `/dev/apex_0`, `libedgetpu.so.1`,
  `libtensorflowlite_c.so`.
- **GPU** : ONNX Runtime CUDA pour STEP2.
- **EffectCraft** : `effectcraft-cli`, panel `MediaSolution.jsx`.
- **After Effects** : pont `cuts`/manifeste ; CEP et JSX restent Python.

## Interface

- Timeline 8 étapes, sélection de séquence, progression (y compris le post
  A5/A6/A7 de STEP8), logs.
- Overlay de logs avec focus trap et auto-ouverture configurable.
- Polling via `PollingManager`.
- Frontend `assets/web` (Vuexy depuis D-085) ; écarts assumés : auto-ouverture
  des logs désactivée par défaut et phase post STEP8 en orange avec statut
  « Post-traitement » (D-050).
- Pas de client desktop natif (Tauri/GTK/WebKit) : décision D-028 ;
  l'interface est `assets/web` servie par le serveur.

## Modèle de production

- Rust est le seul backend, sur `:5019` (déplacé depuis `:5004`, D-089) ; le legacy Python est archivé dans
  `/home/kidpixel/workflow_mediapipe.zip` (D-086).
- Le moniteur Rust est activé depuis le 2026-10-23
  (`webhook.enabled = true`) ; il ne tourne que si le serveur est démarré.
- Les données vivent sous `runtime/` ; `/mnt/cache` est la sortie finalisée.
- Le verrou matériel Rust suit `hardware.lock_path` (défaut `$XDG_RUNTIME_DIR/workflow-rs-hw.lock` ou `/run/user/$UID/workflow-rs-hw.lock`).
- `scripts/start-rust.sh` et `scripts/switch-rust.sh` gèrent le serveur, sans
  synchronisation ni sonde d'un second backend.

## État de validation

- 730 tests unitaires listés (728 exécutés + 2 ignorés), sans matériel.
- QA read-only étape B : Stage 0 35/35, OCR 12/12 synthétiques, logos
  34/39 sur la galerie d'assets, DINOv2 actif par défaut (opt-out) 39/39 en
  union, 0 nouveau faux positif sur les exports GOOD ; validation réelle par
  ablation 14/14 overlays non déclarés, 0/14 avec le projet d'origine, 298
  sauvé par DINOv2 (2/2). `auto_approve_eligible` est vrai sur un `pass`
  complet avec les contrôles requis exécutés, faux sinon.
- Parité STEP2/3/4/5/6 sur les corpus de référence.
- Chaîne STEP1 → STEP8 validée sur `1720 Camille.zip`.
- Shadow STEP5/6 `162/162` sur 20 projets.
- Sync réelle : 911 URL, 96 archives, 640 hash STEP7.
- D-024 : le STEP4 Python régénéré sur `153 Camille` diffère de l'archive ;
  ne pas utiliser `--prefer-raw` sur ce projet.

## Références

- `README.md`
- `AGENTS.md`
- `docs/architecture/CONTRAT-ENVIRONNEMENT.md`
- `docs/lots/LOT-*.md`
- `parity/DRIFT.md`
- `memory-bank/systemPatterns.md`
- `memory-bank/decisionLog.md`
