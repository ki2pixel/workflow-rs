# `workflow-core` et `workflow-schema` — Socle et contrats

**TL;DR** : `workflow-core` centralise la configuration TOML stricte, la résolution/isolation des chemins, les écritures atomiques, le verrou matériel et le modèle des missions A7. `workflow-schema` fige les constantes, schémas JSON et arrondis décimaux compatibles Python (`round2`, `round4`, `round_to`).

## `workflow-core`

| Module (`crates/workflow-core/src/`) | Responsabilité |
| --- | --- |
| `config.rs` | Structures TOML typées (`#[serde(default, deny_unknown_fields)]`), lecture des surcharges `WORKFLOW_*`, validation (`worker_token`, `allow_remote` + `reverse_proxy_auth`, bornes numériques dont `steps.default_timeout_s > 0`, `a1_margin`/`a2_margin` finis ≥ 1, `a2_ocr_threads > 0` et `confidence_weight` dans `[0, 1]`, `step1_source_dir`) et `resolved_paths()` : les chemins relatifs sont résolus par rapport à `server.workdir` et `email_proxy.db` est intégré aux chemins résolus |
| `csv.rs` | `split_csv_line` partagé (RFC 4180 : guillemets, virgules et guillemets doublés) avec retrait du BOM UTF-8 |
| `paths.rs` | `ResolvedPaths` dérivant `projects`, `archives`, `logs`, `downloads`, `history_db` et `email_db` depuis `paths.base` quand omis, avec résolution relative optionnelle depuis `server.workdir` |
| `isolation.rs` | `validate_isolation` : canonicalise sans créer de répertoire et exige que `history_db`, `email_db`, `projects`, `archives`, `logs` et `downloads` restent sous `paths.base` |
| `fsutil.rs` | `hidden_temp_path` (PID + séquence atomique), `create_hidden_temp` (`create_new`), `write_atomic` (`sync_all` + `rename` + fsync parent) |
| `lock.rs` | `HardwareLock` (`flock` via `fs2`, `O_NOFOLLOW`, contrôle d'inode, PID inscrit pour diagnostic) |
| `mission.rs` | `ClientMission`, `VideoInstruction`, normalisation NBSP/apostrophes/accents (`filename_key`), `extract_lot` exigeant un mot `lot` isolé, décodage RFC 2047 avec conversion UTF-8/Latin-1/Windows-1252, `SdmTemplateIndex` exigeant un match unique `(lot, titre)` sur les lots réutilisés (D-090) |
| `error.rs` | `ConfigError` (`thiserror`) |

### Subtilité d'isolation (`WORKFLOW_PATHS_BASE`)

`WORKFLOW_PATHS_BASE` ne remplace que `paths.base`. Les chemins laissés omis dans `config/config.toml` suivent automatiquement ; en revanche, une clé explicite (`paths.projects`, `paths.downloads`, etc.) conserve sa priorité. Pour tout test isolé, utilise un TOML temporaire complet plutôt que la seule variable d'environnement.

Les chemins relatifs du TOML (`paths.mission_overlays`, `paths.models`, `steps.step8.panel_jsx`, `panel_config`, etc.) sont résolus par rapport à `server.workdir`, pas au répertoire courant : `workflow-cli --config /home/kidpixel/workflow-rs/config/config.toml ...` fonctionne depuis `/tmp`. `email_proxy.db` vide ou relatif reste sous `paths.base` ; un chemin explicite hors base est refusé par `validate_isolation`. La validation est pure : `config check` et `config show` ne créent aucun répertoire.

### Verrou matériel

`HardwareConfig::default()` place le verrou dans `$XDG_RUNTIME_DIR/workflow-rs-hw.lock` (ou `/run/user/$UID/workflow-rs-hw.lock`, repli `/tmp/workflow-rs-hw.lock`) afin qu'un nettoyage de `/tmp` ne casse pas l'exclusion mutuelle ; un `hardware.lock_path` explicite reste prioritaire. `HardwareLock::acquire` refuse les liens symboliques (`O_NOFOLLOW`) et recommence si le chemin a été remplacé entre l'ouverture et `flock`.

## `workflow-schema`

| Module (`crates/workflow-schema/src/`) | Responsabilité |
| --- | --- |
| `lib.rs` | Constantes `AUDIO_SUFFIX` (`_audio.json`), `TRACKING_SUFFIX` (`_tracking.json`), `AE_SUFFIX` (`_ae.json`), `VIDEO_EXTENSIONS` |
| `audio.rs` | Types partagés de sortie audio |
| `tracking.rs` | Types partagés de tracking et de réduction |
| `ae.rs` | Types partagés `_ae.json` |
| `round.rs` | `round2`, `round4`, `round_to` : formatage décimal reproduisant le `round()` Python (half-to-even), sans allocation sur le chemin courant via un buffer pile, utilisé à la place de `f64::round` |

### Pourquoi ne pas utiliser `f64::round()`

`f64::round()` arrondit les demi-valeurs loin de zéro, alors que Python applique `round half to even` (`0.60005 → 0.6`, `2919.125 → 2919.12`). Sur des centaines de segments, cet écart casse la comparaison stricte à `1e-6`.

## Contrat `serde_json`

Le workspace active `serde_json = { version = "1", features = ["preserve_order"] }` dans `Cargo.toml`. Toute sérialisation de `_audio.json`, `_tracking.json`, `_ae.json`, `post.json` ou `qa.json` préserve l'ordre d'insertion des clés.

## Vérification rapide

```sh
cargo test -p workflow-core -p workflow-schema
cargo run -p workflow-cli -- config check
cargo run -p workflow-cli -- config show
./target/release/workflow-cli --config config/config.toml config verify-native
```

## Références

- Consommateurs directs : `docs/pipeline/05-step5-reduction.md`, `docs/pipeline/06-step6-ae.md`, `docs/pipeline/09-post-step8.md`
- Fichier maître : `config/config.toml`
