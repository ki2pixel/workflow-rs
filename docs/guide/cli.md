# Référence `workflow-cli`

**TL;DR** : `workflow-cli` est l'unique point d'entrée opérationnel des 8 étapes, du post-traitement A5/A6/A7, du QA, de l'ingestion et de la rétention. `--config` est une option globale dont le défaut (`config/config.toml`) est relatif au répertoire courant.

## Invocation générale

```sh
workflow-cli [--config <CONFIG>] <COMMANDE>
```

- `--config <CONFIG>` : défaut `config/config.toml`. Passer un chemin absolu si tu lances le binaire depuis `/tmp` ou un autre répertoire.
- En production, le serveur exécute `target/release/workflow-cli` (clé `server.workflow_cli`).
- Le code est découpé en `src/cli.rs` (définitions Clap) et `src/commands/*.rs` (un module par sous-commande, avec ses tests) ; `main.rs` charge la configuration, valide l'isolation et retourne un `ExitCode` borné dans `1..=255`. Aucun `std::process::exit` ne court-circuite les destructeurs.

## Table des 16 sous-commandes

| Commande | Sous-actions | Rôle | Effet / garde-fou |
| --- | --- | --- | --- |
| `config` | `check`, `show`, `verify-native` | Valide la configuration TOML/isolation, l'affiche en JSON (secrets masqués) ou vérifie les SHA-256 des bibliothèques natives ONNX/CUDA | Lecture seule ; `verify-native` peut prendre quelques secondes en release (~4 Gio) |
| `history` | `import`, `stats`, `audit` | Gère `download_history.sqlite3` | `import --dry-run` compte sans écrire ; `--replace` écrase |
| `webhook` | `probe` | Interroge le webhook une fois (`--json`, `--plan`) | Lecture seule, n'écrit pas en base |
| `email` | `list`, `show`, `sync`, `test`, `match`, `import`, `audit` | Cache SQLite des missions `email_proxy.php` et audits hors ligne | `sync --dry-run`, `test`, `audit` n'écrivent pas en base |
| `download` | *(direct)* | Télécharge une `--url` vers `--output-dir` avec le moteur du moniteur | Sans écriture d'historique ; `--output-dir` explicite |
| `step1` | `run`, `normalize-only` | Extraction sécurisée ZIP/RAR/TAR et normalisation 1920×1080 25 fps | `run` **supprime** les archives par défaut (pas de dry-run ; utiliser `--keep-archives`) |
| `step2` | `detect` | Détection de scènes TransNetV2 (CUDA nominal) | Prend `hardware.lock_path` ; ignore CSV existants sauf `--force` |
| `step3` | `diarize` | Diarisation audio (YAMNet Coral + ECAPA ONNX + AHC) | Unix uniquement ; prend le verrou ; exige Edge TPU par défaut |
| `step4` | `track` | Tracking BlazeFace/FaceMesh/EfficientDet + parole | Unix uniquement ; prend le verrou ; requiert `.csv` et `_audio.json` |
| `step5` | `project`, `audio`, `video` | Réduction JSON déterministe | Sans `--output`, réécriture atomique en place |
| `step6` | `project`, `build` | Index `_ae.json` et recommandations de segments | Lecture `_tracking.json`, `_audio.json`, `.csv` |
| `step7` | `finalize` | Archivage SHA-256, publication `/mnt/cache`, manifeste | **Supprime** les sources par défaut (`--dry-run`, `--no-delete`) |
| `step8` | `run` | Panel `MediaSolution.jsx` via `effectcraft-cli` + post A5/A6/A7 | `--dry-run`, `--no-post`, `--no-email`, `--no-mission-overlay` |
| `post` | `run` | Post-traitement A5/A6/A7 seul (second `_assist.ecproj`) | `--report-only` n'écrit pas le `.ecproj` assisté |
| `qa` | `run` | Contrôle qualité read-only après export humain (`qa.json`) | Jamais d'écriture dans le corpus, `runtime/` ou `/mnt/cache` |
| `retention` | `plan`, `apply` | Purge contrôlée du runtime | `plan` est lecture seule ; `apply` **supprime** (jamais `/mnt/cache`) |

## Exemples copiables par usage

### Diagnostic sans risque

```sh
cargo run -p workflow-cli -- config check
./target/release/workflow-cli config show
./target/release/workflow-cli --config config/config.toml config verify-native
./target/release/workflow-cli history stats
./target/release/workflow-cli history audit
./target/release/workflow-cli webhook probe --plan
./target/release/workflow-cli email list --lot 136
./target/release/workflow-cli retention plan
```

### Exécution isolée d'étapes

```sh
# STEP1 sans suppression d'archive
./target/release/workflow-cli step1 run --source-dir /tmp/src --keep-archives

# STEP2 / STEP3 / STEP4 (release requis)
./target/release/workflow-cli step2 detect --input-dir /tmp/projet/docs --force
./target/release/workflow-cli step3 diarize --input-dir /tmp/projet/docs
./target/release/workflow-cli step4 track --input-dir /tmp/projet/docs --device tpu

# STEP5 / STEP6 unitaire
./target/release/workflow-cli step5 audio --input /tmp/a.json --output /tmp/a_red.json
./target/release/workflow-cli step5 video --input /tmp/v.json --output /tmp/v_tracking.json --audio /tmp/a_red.json
./target/release/workflow-cli step6 build --tracking /tmp/v_tracking.json --audio /tmp/a_red.json --csv /tmp/v.csv --output /tmp/v_ae.json

# STEP7 dry-run puis isolé
./target/release/workflow-cli step7 finalize --dry-run
./target/release/workflow-cli step7 finalize --no-delete \
  --work-dir /tmp/work --output-dir /tmp/out \
  --archives-dir /tmp/archives --logs-dir /tmp/logs

# STEP8 / Post / QA
./target/release/workflow-cli step8 run --folder /tmp/projet --dry-run
./target/release/workflow-cli post run --folder /tmp/projet --no-email --report-only
./target/release/workflow-cli qa run --video /tmp/export.mp4 --project /tmp/p.ecproj --out /tmp/qa/video
```

### Audit offline des emails A7

```sh
cargo run -p workflow-cli -- email audit --json-dir <emails_json> --assets assets/mission_overlays --json
python3 scripts/audit-a7-benchmark.py <audit.json> [--split 2026-10]
```

## Notes utiles

- **Sorties standards** : dans `step8 run`, les marqueurs `POST_*` partagent `stdout` avec `MS_BATCH_*` pour préserver l'ordre de progression. Dans `post run`, ils passent sur `stderr` afin de laisser le JSON final propre sur `stdout`.
- **Modes CPU** : `--device cpu` (STEP2/STEP3/STEP4) est un chemin explicite de test ou de dépannage, jamais un repli automatique de production.
- **Découverte de l'aide exacte** : `workflow-cli <cmd> --help` et `workflow-cli <cmd> <subcmd> --help` reflètent toujours l'implémentation courante.
- **Manifeste natif** : `config verify-native` contrôle les démarrages STEP2/STEP3/OCR A2 configurés ; les bibliothèques sont aussi vérifiées automatiquement avant tout chargement ONNX Runtime (voir `docs/exploitation/DEPENDANCES-NATIVES.md`).

## Références

- Fiches détaillées par étape : `docs/pipeline/01-step1-extraction.md` à `docs/pipeline/10-qa.md`
- Invocation par le serveur : `crates/workflow-server/src/catalog.rs` et `docs/crates/workflow-server.md`
