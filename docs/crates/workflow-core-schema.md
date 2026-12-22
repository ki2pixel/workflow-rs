# `workflow-core` et `workflow-schema` — Socle et contrats

**TL;DR** : `workflow-core` centralise la configuration TOML stricte, la résolution/isolation des chemins, les écritures atomiques, le verrou matériel et le modèle des missions A7. `workflow-schema` fige les constantes, schémas JSON et arrondis décimaux compatibles Python (`round2`, `round4`, `round_to`).

## `workflow-core`

| Module (`crates/workflow-core/src/`) | Responsabilité |
| --- | --- |
| `config.rs` | Structures TOML typées (`#[serde(default, deny_unknown_fields)]`), lecture des surcharges `WORKFLOW_*` et validation (`worker_token`, `allow_remote` + `reverse_proxy_auth`, bornes numériques, `step1_source_dir`) |
| `paths.rs` | `ResolvedPaths` dérivant `projects`, `archives`, `logs`, `downloads` et `history_db` depuis `paths.base` quand omis |
| `isolation.rs` | `validate_isolation` : canonicalise et exige que `history_db`, `projects`, `archives`, `logs` et `downloads` restent sous `paths.base` |
| `fsutil.rs` | `write_atomic` (temporaire voisin + `sync_all` + `rename` + fsync parent) |
| `lock.rs` | `HardwareLock` (`flock` via `fs2` + PID inscrit pour diagnostic) |
| `mission.rs` | `ClientMission`, `VideoInstruction`, normalisation NBSP/apostrophes/accents (`filename_key`), `SdmTemplateIndex` exigeant un match unique `(lot, titre)` sur les lots réutilisés (D-090) |
| `error.rs` | `ConfigError` (`thiserror`) |

### Subtilité d'isolation (`WORKFLOW_PATHS_BASE`)

`WORKFLOW_PATHS_BASE` ne remplace que `paths.base`. Les chemins laissés omis dans `config/config.toml` suivent automatiquement ; en revanche, une clé explicite (`paths.projects`, `paths.downloads`, etc.) conserve sa priorité. Pour tout test isolé, utilise un TOML temporaire complet plutôt que la seule variable d'environnement.

## `workflow-schema`

| Module (`crates/workflow-schema/src/`) | Responsabilité |
| --- | --- |
| `lib.rs` | Constantes `AUDIO_SUFFIX` (`_audio.json`), `TRACKING_SUFFIX` (`_tracking.json`), `AE_SUFFIX` (`_ae.json`), `VIDEO_EXTENSIONS` |
| `audio.rs` | Types partagés de sortie audio |
| `tracking.rs` | Types partagés de tracking et de réduction |
| `ae.rs` | Types partagés `_ae.json` |
| `round.rs` | `round2`, `round4`, `round_to` : formatage décimal reproduisant le `round()` Python (half-to-even), utilisé à la place de `f64::round` |

### Pourquoi ne pas utiliser `f64::round()`

`f64::round()` arrondit les demi-valeurs loin de zéro, alors que Python applique `round half to even` (`0.60005 → 0.6`, `2919.125 → 2919.12`). Sur des centaines de segments, cet écart casse la comparaison stricte à `1e-6`.

## Contrat `serde_json`

Le workspace active `serde_json = { version = "1", features = ["preserve_order"] }` dans `Cargo.toml`. Toute sérialisation de `_audio.json`, `_tracking.json`, `_ae.json`, `post.json` ou `qa.json` préserve l'ordre d'insertion des clés.

## Vérification rapide

```sh
cargo test -p workflow-core -p workflow-schema
cargo run -p workflow-cli -- config check
cargo run -p workflow-cli -- config show
```

## Références

- Consommateurs directs : `docs/pipeline/05-step5-reduction.md`, `docs/pipeline/06-step6-ae.md`, `docs/pipeline/09-post-step8.md`
- Fichier maître : `config/config.toml`
