---
name: workflow-operator
description: Exploiter le pipeline Rust workflow-rs (8 étapes, CLI, serveur 5019, verrous) sans toucher à l'archive legacy Python (D-086).
---

# Opérateur workflow-rs

Cette skill décrit l'exploitation du pipeline Rust. Elle s'appuie sur
`AGENTS.md`, `.agents/rules/codingstandards.md` et
`docs/architecture/CONTRAT-ENVIRONNEMENT.md`.

## 1. Architecture et responsabilités

| Étape | Module Rust | Commande CLI | Sortie principale |
| --- | --- | --- | --- |
| STEP1 | `workflow-steps::step1` | `step1 run` / `step1 normalize-only` | `<projet>/docs/` normalisé |
| STEP2 | `step2` | `step2 detect` | `<stem>.csv` |
| STEP3 | `step3` | `step3 diarize` | `<stem>_audio.json` |
| STEP4 | `step4` | `step4 track` | `<stem>_tracking.json` |
| STEP5 | `step5` | `step5 project` / `audio` / `video` | JSON réduits |
| STEP6 | `step6` | `step6 project` / `build` | `<stem>_ae.json` |
| STEP7 | `step7` | `step7 finalize` | copie finalisée + manifeste |
| STEP8 | `step8` | `step8 run` | `<video>_9x16.ecproj` brut |
| A5/A6/A7 | `post` (hook après STEP8) | `post run` | `<video>_9x16_assist.ecproj` + `docs/post/<projet_assisté>/` ; sidecar `<docs>/<stem>_mission.json` si missions |

- Le serveur `workflow-server` écoute sur **5019** (déplacé depuis 5004, D-089) et délègue à
  `workflow-cli`. Il ne contient pas la logique métier.
- `workflow-cli` est l'unique entrée opérationnelle. Aucun fallback Python.
- La config est `config/config.toml` ; `--config` est global.

## 2. Règles d'or

1. **Rust est le seul backend.** Le legacy Python est archivé dans
   `/home/kidpixel/workflow_mediapipe.zip` (D-086) : pas de `:5003`, pas de
   synchronisation inter-backends.
2. **Ne jamais lancer deux étapes matérielles en parallèle** (le verrou
   `hardware.lock_path` (défaut `$XDG_RUNTIME_DIR/workflow-rs-hw.lock` ou `/run/user/$UID/workflow-rs-hw.lock`) les sérialise).
3. **Le verrou matériel Rust suit `hardware.lock_path` (défaut `$XDG_RUNTIME_DIR/workflow-rs-hw.lock` ou `/run/user/$UID/workflow-rs-hw.lock`).**
4. **`runtime/` est la production locale** : pas de test destructif, pas de
   `retention apply` sans plan.
5. **`/mnt/cache` est une sortie finalisée** : ne pas y écrire depuis un test.
6. **L'archive legacy est en lecture seule** : ne pas la modifier.
7. **Toujours passer `--config`** quand on exécute depuis un autre répertoire.

## 3. Commandes d'exploitation

### Construire et vérifier

```sh
cargo build --release -p workflow-server -p workflow-cli
cargo run -p workflow-cli -- config check
cargo run -p workflow-cli -- config show
```

### Lancer une étape

```sh
cargo run --release -p workflow-cli -- --config config/config.toml step1 run \
  --source-dir runtime/downloads

cargo run --release -p workflow-cli -- --config config/config.toml step2 detect \
  --input-dir runtime/projets_extraits

cargo run --release -p workflow-cli -- --config config/config.toml step3 diarize \
  --input-dir runtime/projets_extraits --edgetpu vendor/libedgetpu.so.1

cargo run --release -p workflow-cli -- --config config/config.toml step4 track \
  --input-dir runtime/projets_extraits --device tpu

cargo run --release -p workflow-cli -- --config config/config.toml step5 project \
  --work-dir runtime/projets_extraits --keyword Camille

cargo run --release -p workflow-cli -- --config config/config.toml step6 project \
  --work-dir runtime/projets_extraits --keyword Camille

cargo run --release -p workflow-cli -- --config config/config.toml step7 finalize --dry-run

cargo run --release -p workflow-cli -- --config config/config.toml step8 run --dry-run

# Post-traitement A5/A6/A7 : hook automatique après STEP8 réussi.
cargo run --release -p workflow-cli -- --config config/config.toml step8 run \
  --folder <dossier_projet> --no-post
cargo run --release -p workflow-cli -- --config config/config.toml post run \
  --folder <dossier_projet>
```

### Serveur

```sh
set -a; source config/launcher.env; set +a
./scripts/switch-rust.sh check
./scripts/switch-rust.sh start
./scripts/switch-rust.sh status
./scripts/switch-rust.sh stop
```

Le lanceur `scripts/start-rust.sh` est interactif : il crée les secrets,
démarre le serveur et ouvre Firefox, sans aucune synchronisation externe. Pour
un usage agent, préférer `switch-rust.sh`.

## 4. État et diagnostic

- `GET /api/step_status/STEP4` : état sans logs.
- `GET /status/STEP4` : état avec logs.
- `GET /sequence/status` : état de la séquence.
- Toutes les routes hors page `/` et assets statiques (lecture, statut, logs, monitoring, mutations) exigent `X-Worker-Token`.
- Les journaux serveur par étape sont `runtime/logs/step_STEPx.log` (rotation) ;
  les journaux de traitement restent sous `runtime/logs/stepN/`.
- Le serveur sérialise les étapes : un deuxième lancement renvoie **409**.
- Un arrêt expose `stopping` puis `stopped` ; le créneau reste occupé jusqu'à
  la mort réelle du sous-processus.

## 5. Sécurité et production

- Le serveur exige une base sous `paths.base` et refuse les jetons par défaut.
  Un hôte non-loopback exige `server.allow_remote = true` et `server.reverse_proxy_auth = true` (reverse proxy authentifiant). Les garde-fous
  legacy (port 5003, `workflow-hw.lock`) ont été retirés (D-086).
- Le moniteur webhook refuse une base vide et exige
  `steps.step1.source_dir == paths.downloads`.
- `step1 run` supprime les archives après succès par défaut.
- `step1 normalize-only` rattrape les vidéos déjà extraites hors profil
  1920×1080 (4K réduite, 720p agrandie) sans `--force` ; relancer STEP2 à
  STEP8 ensuite, car les artefacts aval existants deviennent obsolètes (D-088).
- Un STEP8 réussi publie aussi `<video>_9x16_assist.ecproj` et les rapports
  `docs/post/` : le brut reste intact. A7 ajoute le sidecar
  `<docs>/<stem>_mission.json` quand des missions sont disponibles et que
  `mission_overlay` est actif. Utiliser `--no-post` pour désactiver le hook,
  `--no-email` pour isoler proxy/cache de missions, `--no-mission-overlay`
  pour auditer sans insérer, ou `post run --report-only` pour calculer les
  rapports sans publier d'assist. Ne pas traiter l'assist comme le projet brut.
- `step7 finalize` supprime la source par défaut ; utiliser `--no-delete` ou
  `--dry-run` pour un test.
- `retention plan` avant `retention apply`.
- La commande `workflow-cli sync` et `scripts/sync-backends.sh` ont été retirées
  avec l'archivage du legacy Python (D-086) ; `history import` reste disponible
  pour importer une base compatible en lecture seule.

## 6. Frontend et AE

- `assets/web` est l'interface web Vuexy v10.11.1 / Bootstrap 5.3.5 de
  `workflow-rs` (D-085) ; ne pas y ajouter de logique Rust ni de dépendance npm.
- `assets/effectcraft/MediaSolution.jsx` est la copie du panel ; STEP8 ne le
  modifie pas.
- Le panneau CEP et les JSX continuent d'appeler Python (D-022).

## 7. Tests et docs

- `cargo test --workspace` (823 tests listés, 821 exécutés + 2 ignorés, sans
  matériel).
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`.
- Parité : `scripts/shadow-step56.py`, `scripts/validate-lot5.py`, ainsi que
  les outils gelés `scripts/validate-step1.py` et `tools/parity/parity.py`
  (archive legacy extraite requise, D-086).
- Docs : `README.md`, `docs/lots/LOT-*.md`, `docs/architecture/CONTRAT-ENVIRONNEMENT.md`,
  `parity/DRIFT.md`, `memory-bank/`.

## 8. Ressource

- `resources/step_command_matrix.md` : matrice des 8 étapes (commande, logs,
  prérequis, options destructives).
