# `workflow-server` — Orchestrateur HTTP

**TL;DR** : `workflow-server` (Axum, port `5019` depuis D-089) gère l'état des 8 étapes en mémoire, sérialise les exécutions et les séquences, lance `workflow-cli` en sous-processus, héberge `IngestionService` et sert l'interface web Vuexy. Il ne lie **aucune** logique métier de traitement vidéo.

## Le problème résolu

Le serveur doit répondre en continu au polling du tableau de bord tout en exécutant des traitements lourds (CUDA, Coral Edge TPU, FFmpeg, EffectCraft). Isoler chaque étape dans un sous-processus `workflow-cli` empêche qu'un crash natif ou une fuite mémoire n'emporte le serveur HTTP.

## Organisation interne

| Module (`crates/workflow-server/src/`) | Responsabilité |
| --- | --- |
| `main.rs` | Chargement TOML, garde-fous (`validate_isolation`, token, `allow_remote`), `--check` (inclut `source_step1`, `cli` et les bibliothèques `step3`/`step4` tflite/edgetpu lues par `switch-rust.sh`), `bind_listener` **avant** le spawn du moniteur webhook (D-089) |
| `http.rs` | Routeur Axum (16 routes + `/static` + `/sound-design`), middleware `security_headers`, rendu Minijinja, `authorize()`, validation stricte de `/run_custom_sequence` (liste non vide, sans doublon), `/api/system_monitor` (GPU `nvidia-smi` timeout 2 s + cache TTL 5 s, statut moniteur en `spawn_blocking`), lecture confinée des logs |
| `catalog.rs` | Catalogue unique `StepKey` (`STEP1`–`STEP8`), noms affichés, timeouts (`timeout_s`), journaux spécifiques et construction explicite des commandes `workflow-cli` |
| `state.rs` | État thread-safe (`StepPhase`, réservation atomique d'étape, séquences avec comptage de chaque fin d'étape, anneau de logs borné par `max_step_log_bytes`) |
| `runner.rs` | Lancement du sous-processus `workflow-cli`, collecte stdout/stderr, arrêt propre (`SIGTERM` puis `SIGKILL` sur le groupe de processus), finalisation du journal même sur erreur `try_wait`, rotation des logs `<nom>.1` à `<nom>.5` et gestion des timeouts |
| `sequence.rs` | Exécution séquentielle d'une liste d'étapes avec arrêt anticipé sur échec ou demande utilisateur, garde RAII `SequenceGuard` libérant `sequence_running` sur panique/annulation, audit SQLite de séquence en `spawn_blocking` |
| `progress.rs` | Parsing temps réel et monotone des marqueurs `YAMNET_PROGRESS`, `ECAPA_PROGRESS`, `INTERNAL_PROGRESS`, `SKIP_NO_AUDIO`, `MS_BATCH_*`, `POST_*` ; 18 motifs compilés une seule fois via `OnceLock` |
| `db.rs` | Connexion SQLite partagée avec `workflow-ingest` (`runtime/download_history.sqlite3`) |
| `error.rs` | Erreurs typées converties en réponses HTTP |

## Ordre de démarrage critique (D-089)

`main.rs` appelle `bind_listener` **avant** `state.ingestion.spawn_monitor()`. Ainsi, si le port `5019` est déjà occupé, le processus s'arrête immédiatement sans démarrer un second moniteur webhook en parallèle.

## Garde-fous au démarrage

- Refus d'un `server.worker_token` vide, par défaut ou préfixé par `dev-`.
- Refus d'un `server.host` non-loopback sans `server.allow_remote = true` ; `allow_remote = true` exige aussi `server.reverse_proxy_auth = true` (reverse proxy authentifiant obligatoire).
- Toutes les routes hors page `/` et assets statiques passent par `authorize()` (`X-Worker-Token`) ; CSP sans `'unsafe-inline'`.
- Refus d'une base SQLite ou d'un répertoire de travail hors `paths.base` (`validate_isolation`).
- Avec `webhook.enabled = true`, refus si `download_history` est vide (`require_history = true`) ou si `steps.step1.source_dir != paths.downloads`.

## Commandes

```sh
# Validation complète de la configuration serveur (avec secrets chargés)
./target/release/workflow-server --config config/config.toml --check

# Démarrage direct (préférer scripts/switch-rust.sh en exploitation)
./target/release/workflow-server --config config/config.toml
```

## Références

- Routes et formats JSON : `docs/architecture/API-HTTP.md`
- Bilan de lot : `docs/lots/LOT-5-ORCHESTRATOR.md`
- Frontend servi : `docs/crates/frontend-web.md`
- Sécurité et arrêt propre : `docs/exploitation/SECURITE.md`, `docs/exploitation/MONITORING.md`
