# Démarrage rapide

**TL;DR** : compile `workflow-cli` et `workflow-server` en `--release`, renseigne les secrets dans `config/launcher.env`, valide l'environnement avec `./scripts/switch-rust.sh check`, puis démarre sur `http://127.0.0.1:5019`. Rust est le seul backend de production depuis D-086.

## Le problème au premier lancement

Le pipeline dépend de binaires et de modèles ignorés par git (`assets/models/*`, `vendor/*.so*`), d'outils système (`ffmpeg`, `ffprobe`, `unrar`, `effectcraft-cli`), d'un périphérique Coral (`/dev/apex_0`) et d'un GPU CUDA. Lancer le serveur sans vérifier ces prérequis échoue tard, parfois au milieu d'un lot.

## Prérequis système et locaux

| Élément | Rôle | Où le vérifier |
| --- | --- | --- |
| Rust `>= 1.86` (édition 2021) | Compilation du workspace (8 crates) | `rustc --version` |
| `ffmpeg` / `ffprobe` | STEP1 à STEP4, post-STEP8, QA | `command -v ffmpeg ffprobe` |
| `unrar` | Extraction des archives `.rar` (STEP1) | `command -v unrar` |
| `effectcraft-cli` (`>= 0.13`, `0.27.0` sur la machine de référence) | Rendu headless STEP8 | `effectcraft-cli --version` |
| Modèles `assets/models/` | Poids STEP2, STEP3, STEP4, OCR/DINOv2/YuNet | `assets/models/manifest.toml` |
| `vendor/libtensorflowlite_c.so` | FFI TFLite C (STEP3/STEP4) | produit par `scripts/build-tflite-c.sh` |
| `vendor/libedgetpu.so.1` + `/dev/apex_0` | Coral Edge TPU (STEP3/STEP4) | `ls -l /dev/apex_0` |
| `vendor/libonnxruntime.so.1.23.2` | ECAPA (STEP3) et repli CPU de l'OCR A2 | `assets/models/native/manifest.toml`, `config verify-native` |
| Runtime ONNX Runtime 1.23 CUDA | STEP2 TransNetV2 et OCR A2 CUDA (D-087) | `/mnt/venv_ext4/transnet_cv5_env/lib/python3.11/...` et manifeste natif |
| `assets/mission_overlays/` | Banque centrale de repli A7 (PNG versionnés, MOV ignorés) | `docs/lots/LOT-12.2-BANQUE-CENTRALE.md` |

Sur une machine neuve, `assets/models/` peut être repeuplé en extrayant l'archive legacy `/home/kidpixel/workflow_mediapipe.zip` puis en exécutant l'outil gelé :

```sh
WORKFLOW_LEGACY_ROOT=<dossier_extrait> python3 scripts/import-models.py
```

## 1. Compiler en release

`config/config.toml` pointe vers `target/release/workflow-cli`. STEP2, STEP3, STEP4, STEP8 et le serveur doivent tourner en `--release` :

```sh
cargo build --release -p workflow-server -p workflow-cli
```

## 2. Configurer les secrets sans toucher au TOML

Les secrets ne sont jamais stockés dans `config/config.toml` (versionné). Utilise `config/launcher.env` (`chmod 600`, ignoré par git) ou les variables d'environnement :

- `WORKFLOW_SERVER_SECRET_KEY` (alias de transition : `FLASK_SECRET_KEY`, conservé pour compatibilité mais sans rôle d'authentification) ;
- `WORKFLOW_SERVER_WORKER_TOKEN` (alias de transition : `INTERNAL_WORKER_COMMS_TOKEN`) ;
- surcharges optionnelles : `WORKFLOW_SERVER_PORT`, `WORKFLOW_SERVER_ALLOW_REMOTE`, `WORKFLOW_SERVER_REVERSE_PROXY_AUTH`, `WORKFLOW_PATHS_BASE`, `WORKFLOW_WEBHOOK_URL`, `WORKFLOW_WEBHOOK_ENABLED`, `WORKFLOW_PATHS_DOWNLOADS`, `WORKFLOW_STEP1_SOURCE_DIR`.

Le serveur refuse les jetons vides, par défaut ou préfixés par `dev-`. Hors loopback, `server.allow_remote = true` exige `server.reverse_proxy_auth = true` (reverse proxy authentifiant obligatoire).

## 3. Vérifier la configuration et le préflight

Sans secrets (lecture et validation du TOML et de l'isolation `paths.base`) :

```sh
cargo run -p workflow-cli -- config check
```

Vérification des empreintes SHA-256 des bibliothèques natives ONNX Runtime/CUDA/cuDNN (runtime GPU, providers, paquets `nvidia/*`, runtime CPU) :

```sh
./target/release/workflow-cli --config config/config.toml config verify-native
```

Cette vérification est aussi exécutée par le préflight complet ; elle lit ~4 Gio et prend quelques secondes en `--release`.

Préflight complet (secrets, outils, bibliothèques TPU, port `5019`, source STEP1, manifeste natif) :

```sh
set -a; source config/launcher.env; set +a
./scripts/switch-rust.sh check
```

## 4. Démarrer ou arrêter le serveur

Pour un usage non interactif (scripts, agents) :

```sh
set -a; source config/launcher.env; set +a
./scripts/switch-rust.sh start
./scripts/switch-rust.sh status
./scripts/switch-rust.sh stop
```

Pour un usage poste de travail, `./scripts/start-rust.sh` (lancé par `~/Bureau/Rust_Workflow.desktop`) génère les secrets au premier lancement, démarre le serveur sur `:5019` (ou sur `WORKFLOW_SERVER_PORT` s'il est défini dans `config/launcher.env`), ouvre Firefox et suit les journaux.

> **Attention** : le `config/config.toml` versionné active le vrai webhook (`enabled = true`, `dry_run = false`) et pointe vers `runtime/` et `/mnt/cache`. Pour tout essai isolé, utilise un TOML copié avec `webhook.enabled = false` et `paths.base` dans `/tmp`.

## Erreurs courantes au démarrage

| Symptôme | Cause probable | Correction |
| --- | --- | --- |
| `Address already in use (os error 98)` | Port `5019` déjà occupé (ex. ancienne instance) | `./scripts/switch-rust.sh status`, ou changer `server.port` (D-089) |
| Isolation refusée (`paths.history_db` ou `projects` hors `paths.base`) | Clé explicite dans le TOML malgré `WORKFLOW_PATHS_BASE` | Utiliser un fichier TOML temporaire complet |
| Refus au démarrage du moniteur webhook | Base `download_history.sqlite3` vide (`require_history = true`) ou `steps.step1.source_dir != paths.downloads` | Importer l'historique (`workflow-cli history import`) ou désactiver `webhook.enabled` en test |
| Échec `workflow-server --check` sur le token | `WORKFLOW_SERVER_WORKER_TOKEN` absent, vide ou préfixé `dev-` | Sourcer `config/launcher.env` |

## Règle d'or

**Ne teste jamais contre `runtime/` ni `/mnt/cache`.** Copie `config/config.toml` dans `/tmp`, désactive `[webhook]` et `[email_proxy]`, et passe `--config` explicitement.

## Pour aller plus loin

- Dépendances natives, manifeste SHA-256 et politique `ort`/CI : `docs/exploitation/DEPENDANCES-NATIVES.md`
- Architecture du workspace : `docs/guide/architecture.md`
- Référence des commandes CLI : `docs/guide/cli.md`
- Flux des étapes : `docs/pipeline/00-vue-ensemble.md`
- Sécurité et exposition réseau : `docs/exploitation/SECURITE.md`, `docs/exploitation/SWITCH-PUBLIC.md`
