# Architecture de workflow-rs

**TL;DR** : `workflow-rs` est un workspace Cargo de 8 crates. Le serveur Axum (`:5019`) n'embarque aucune logique métier : il sérialise l'état, protège le matériel via `hardware.lock_path` et délègue chaque étape à un sous-processus `workflow-cli`.

## Le problème résolu

Le pipeline enchaîne des charges hétérogènes : extraction sécurisée d'archives, transcodage FFmpeg, inférence CUDA (`TransNetV2`, OCR A2), inférence Coral Edge TPU (YAMNet, BlazeFace/FaceMesh, EfficientDet), réduction JSON déterministe, génération headless EffectCraft, post-traitement et contrôle qualité. Exécuter tout dans le processus HTTP exposerait le tableau de bord aux plantages matériels, aux fuites VRAM/FFI et aux accès concurrents sur `/dev/apex_0`.

La frontière retenue est le **sous-processus** : `workflow-server` orchestre et suit la progression, tandis que `workflow-cli` porte toute l'exécution métier et peut être appelé seul en ligne de commande.

## Cartographie du workspace

```mermaid
flowchart TB
    Web["assets/web (Vuexy v10.11.1, ES modules)"] <-->|"HTTP polling / X-Worker-Token"| Srv["workflow-server (axum :5019)"]
    Srv -->|"spawn subprocess"| Cli["workflow-cli (16 sous-commandes)"]
    Srv --> Ingest["workflow-ingest (webhook, SQLite, R2/Dropbox, email_proxy)"]
    Cli --> Steps["workflow-steps (step1..step8, post, qa, vision, template, retention)"]
    Cli --> Ingest
    Steps --> Tpu["workflow-tpu (FFI TFLite / Edge TPU)"]
    Steps --> Schema["workflow-schema (contrats JSON & arrondis Python)"]
    Steps --> Core["workflow-core (config TOML, paths, isolation, lock, mission)"]
    Ingest --> Core
    Bridge["workflow-bridge (After Effects: cuts / analyze_manifest)"] --> Schema
    Bridge --> Core
    Srv --> Core
    Tpu -. "verrou hardware.lock_path" .-> HW["Coral /dev/apex_0 & GPU CUDA"]
    Steps -. "FFmpeg / ONNX Runtime / effectcraft-cli" .-> HW
```

| Crate | Rôle | Fiche dédiée |
| --- | --- | --- |
| `workflow-core` | Config TOML typée (`deny_unknown_fields`), chemins résolus, isolation `paths.base`, verrou matériel, écritures atomiques, modèle `mission` | `docs/crates/workflow-core-schema.md` |
| `workflow-schema` | Structures JSON partagées et arrondis décimaux compatibles Python (`round2`, `round4`, `round_to`) | `docs/crates/workflow-core-schema.md` |
| `workflow-steps` | Implémentations STEP1–STEP8, `template` (SDM/LPHDF), `post/` (A1–A7), `qa/` (read-only), `vision/` et `retention` | `docs/pipeline/00-vue-ensemble.md` |
| `workflow-cli` | Point d'entrée opérationnel unique (pipeline, historique, webhook, email, post, QA, rétention) | `docs/guide/cli.md` |
| `workflow-server` | Orchestrateur HTTP Axum (`:5019`), état en mémoire, séquences, télémétrie, rendu Minijinja | `docs/crates/workflow-server.md` |
| `workflow-ingest` | Moniteur webhook, normalisation d'URL, SQLite `download_history`, téléchargements `.part`/`Range`, client `email_proxy` | `docs/crates/workflow-ingest.md` |
| `workflow-bridge` | Binaire autonome pour After Effects (`cuts` et `analyze_manifest`) ; le panneau CEP reste sur Python (D-022) | `docs/crates/workflow-bridge.md` |
| `workflow-tpu` | Chargement dynamique de `libtensorflowlite_c.so` et `libedgetpu.so.1`, session transactionnelle, binaire spike | `docs/crates/workflow-tpu.md` |

Le crate `workflow-sync` (synchronisation inter-backends Python ↔ Rust) a été supprimé lors du décommissionnement du legacy (D-086).

## Trois frontières structurantes

### 1. Isolation du runtime

Tous les répertoires mutables (`projects`, `archives`, `logs`, `downloads`, `history_db`) doivent résider sous `paths.base` (`runtime/` en production). `workflow_core::isolation::validate_isolation` vérifie cette contrainte après canonicalisation, côté serveur comme côté CLI (`config check`). `/mnt/cache` (`paths.finalized`) reçoit uniquement les projets publiés par STEP7 et n'est jamais nettoyé par `retention`.

### 2. Sérialisation matérielle

Le serveur n'autorise qu'une étape ou séquence active à la fois. Les commandes CLI matérielles (STEP2, STEP3, STEP4, OCR CUDA en post-STEP8) acquièrent en plus un verrou exclusif `flock` via `HardwareLock` (`hardware.lock_path`, avec PID inscrit pour diagnostic ; défaut `$XDG_RUNTIME_DIR/workflow-rs-hw.lock` ou `/run/user/$UID/workflow-rs-hw.lock` pour rester hors de `/tmp`). L'ouverture refuse les liens symboliques (`O_NOFOLLOW`) et vérifie que le chemin désigne toujours l'inode verrouillé ; le verrou est libéré à la fermeture du descripteur (`Drop`). STEP1 ne le prend que par archive, juste avant la normalisation GPU, jamais pendant l'extraction CPU/disque.

Les longs sous-processus (`ffmpeg`, `unrar`, etc.) sont lancés dans leur propre groupe et enregistrés via `process::ChildGuard`. Le gestionnaire `SIGTERM`/`SIGINT` ne fait qu'écrire dans un self-pipe ; un thread dédié envoie `SIGTERM` aux groupes suivis, attend une grâce de 5 s puis escalade en `SIGKILL` avant de quitter avec `128 + signal`.

### 3. Contrats déterministes et écritures atomiques

- `serde_json` active `preserve_order` au niveau workspace : l'ordre d'insertion des clés JSON est contractuel (notamment `_audio.json`, `_tracking.json`, `_ae.json`, `post.json`, `qa.json`).
- Les écritures JSON et manifestes passent par fichier temporaire voisin + `sync_all` + `rename` (`workflow_core::fsutil::write_atomic`).
- Les arrondis de parité utilisent `workflow_schema::round::{round2, round4, round_to}` (half-to-even Python), jamais `f64::round`.

## Stockage persistant

| Emplacement | Contenu | Propriétaire |
| --- | --- | --- |
| `runtime/download_history.sqlite3` | URL téléchargées et échecs/cooldown (`WAL`, `busy_timeout`) | `workflow-ingest` |
| `runtime/email_missions.sqlite3` | Cache dédié des missions `email_proxy.php` (jamais fusionné avec l'historique) | `workflow-ingest` (`email`) |
| `runtime/downloads/` | Archives `.zip`/`.rar` récupérées par le moniteur webhook | `workflow-ingest` → STEP1 |
| `runtime/projets_extraits/` | Projets extraits et en cours de traitement | STEP1 → STEP7 |
| `runtime/archives/` | Analyses archivées par SHA-256 de la vidéo | STEP7 |
| `runtime/logs/` | Journaux par étape, `processed_archives.txt`, manifestes STEP7, rapports STEP8 | STEP1–STEP8 |
| `/mnt/cache` | Projets finalisés, `.ecproj` bruts et `_assist`, artefacts `docs/post/` | STEP7, STEP8, post |

## Trade-offs assumés

| Choix | Ce qu'on gagne | Ce qu'on paie |
| --- | --- | --- |
| Serveur → sous-processus `workflow-cli` | Isolation des crashs FFI/GPU/Coral, CLI identique à la prod | Coût de spawn par étape, parsing de progression sur stdout |
| Configuration TOML typée (`deny_unknown_fields`) | Fautes de frappe détectées au démarrage, zéro valeur magique cachée | Toute nouvelle option exige code + doc + TOML |
| Un seul serveur actif en mémoire | Cohérence simple de l'état des étapes et du matériel | Pas de haute disponibilité horizontale (non requise) |
| Frontend sans build (ES modules + Vuexy offline) | Zéro chaîne Node/bundler, CSP stricte | Discipline manuelle de cache-busting (`no-store` sur `/static/`) |

## Règle d'or

**Le contrat des artefacts et la sérialisation matérielle passent avant tout.** Toute nouvelle fonctionnalité respecte l'isolation `paths.base`, l'ordre des clés JSON et l'exécution par `workflow-cli`.

## Références

- `docs/pipeline/00-vue-ensemble.md` (flux STEP1 → QA)
- `docs/architecture/API-HTTP.md` (contrat Axum `:5019`)
- `docs/architecture/CONTRAT-ENVIRONNEMENT.md` (contrat historique Python → Rust)
- `parity/DRIFT.md` (écarts assumés `D-xxx`)
