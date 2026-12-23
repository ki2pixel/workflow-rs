# Guide de développement

**TL;DR** : aucune CI distante n'est configurée. Avant de conclure une modification, lance `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` et, si le serveur ou les étapes matérielles sont touchés, recompile `workflow-server` et `workflow-cli` en `--release`.

## Le problème à éviter

Sans garde-fous locaux, une modification peut casser un contrat JSON silencieux (ordre des clés, arrondi Python half-to-even), introduire un `unwrap()` paniquant en production ou déclencher un accès réel au webhook / à `/mnt/cache`. Ce guide rassemble les réflexes communs pour modifier `workflow-rs` proprement.

## Conventions du dépôt

- **Langue** : documentation, commentaires, logs et messages utilisateur en français ; identifiants de code, commandes et commits en anglais.
- **Erreurs** : `thiserror` aux frontières de bibliothèque (`workflow-core`, `workflow-ingest`, `workflow-tpu`, `workflow-steps`), `anyhow` dans les binaires (`workflow-cli`, `workflow-server`). Aucun `unwrap()` en chemin de production.
- **Configuration** : `#[serde(default, deny_unknown_fields)]`. Tout nouveau champ dans `config.rs` a une valeur par défaut sûre (les fonctionnalités expérimentales ou gardes s'activent explicitement dans `config/config.toml`).
- **Parité numérique et JSON** : utiliser `workflow_schema::round::{round2, round4, round_to}` et préserver l'ordre d'insertion `serde_json` (`preserve_order`). Écrire les artefacts via `workflow_core::fsutil::write_atomic`.
- **Quirks legacy** : vérifier `parity/DRIFT.md` avant de « corriger » un comportement surprenant (ex. D-002, D-004, D-016).

## Où placer une modification

| Besoin | Emplacements à mettre à jour |
| --- | --- |
| Nouvelle option de configuration | `crates/workflow-core/src/config.rs` (+ tests), `config/config.toml` si activée, fiche `docs/pipeline/` concernée |
| Logique STEP1–STEP8 | `crates/workflow-steps/src/stepN` (dossier ou `stepN.rs`) |
| Règle post-STEP8 (A1–A7) ou bypass | `crates/workflow-steps/src/post/` ou `template.rs` |
| Contrôle QA read-only | `crates/workflow-steps/src/qa/` (incrémenter la version de cache/schéma si la sémantique change) |
| Helper vision / OCR / logo partagé | `crates/workflow-steps/src/vision/` |
| Nouvelle commande ou option CLI | `crates/workflow-cli/src/cli.rs` et le module `crates/workflow-cli/src/commands/*` concerné (+ tests de garde-fou) |
| Exposition serveur d'une étape / route | `crates/workflow-server/src/catalog.rs` et/ou `http.rs` |
| Frontend Vuexy | `assets/web/templates/index_new.html`, `assets/web/static/` |

## ❌ / ✅ — Erreurs fréquentes

```text
❌ Lancer `cargo test` après avoir édité un test matériel et conclure à la parité
✅ La suite unitaire ne charge ni GPU, ni Coral, ni modèles. Compléter par un
   run `--release` isolé dans `/tmp` ou par les scripts `validate-lot5.py` /
   `shadow-step56.py`.

❌ Modifier `config/config.toml` en place pour un essai local
✅ Copier le fichier dans `/tmp/test.toml`, mettre `webhook.enabled = false` et
   `email_proxy.enabled = false`, pointer `paths.base` vers `/tmp/...` et passer
   `--config /tmp/test.toml`.

❌ Utiliser `f64::round()` sur un champ de parité STEP5/STEP6
✅ Utiliser `workflow_schema::round::{round2, round4, round_to}` (half-to-even).
```

## Boucle de validation locale

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Pour filtrer rapidement une étape ou un module :

```sh
cargo test -p workflow-steps step6 --lib
cargo test -p workflow-steps post::a7 --lib
```

Pour mettre à jour les binaires appelés par `scripts/switch-rust.sh` et `workflow-server` :

```sh
cargo build --release -p workflow-server -p workflow-cli
```

Pour générer la documentation Rust interne des modules (`//!` et `///`) :

```sh
cargo doc --workspace --no-deps
```

## Tests isolés des étapes

Les tests unitaires vivent en `#[cfg(test)]` inline (pas de dossier `tests/`). Pour rejouer une étape sur des données réelles sans toucher à la production :

- `step7 finalize` : toujours commencer par `--dry-run`, puis utiliser `--work-dir`, `--output-dir`, `--archives-dir`, `--logs-dir` sous `/tmp` et `--no-delete`.
- `step8 run` / `post run` : utiliser `--folder /tmp/...`, `--no-email` pour couper le proxy mission, ou `--report-only` pour ne pas publier de `.ecproj`.
- `retention` : toujours lancer `retention plan` avant `retention apply`.
- `step1 run` : **aucun mode dry-run** ; utiliser un dossier source temporaire et `--keep-archives`.

Détail complet : `docs/exploitation/TESTS-ET-PARITE.md`.

## Synchroniser la documentation

- `docs/guide/`, `docs/pipeline/`, `docs/crates/`, `docs/architecture/API-HTTP.md` et `docs/exploitation/{SECURITE,MONITORING,TESTS-ET-PARITE}.md` reflètent l'état **courant**.
- `docs/lots/`, `docs/validation/` et `docs/etudes/` sont des **preuves datées** : ne pas réécrire leur historique pour masquer une ancienne mesure.
- Les décisions durables vont dans `memory-bank/decisionLog.md` (et un ADR dans `docs/decisions/DECISION-<SUJET>.md` si structurant) ; les écarts legacy assumés vont dans `parity/DRIFT.md`.

## Règle d'or

**Code, mesures et `parity/DRIFT.md` priment sur les anciens rapports.** Si un document contredit le code, vérifie lequel décrit un comportement voulu puis corrige la doc vivante.
