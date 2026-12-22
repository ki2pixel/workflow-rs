---
name: workflow-docs-updater-plus
description: Synchroniser la documentation Rust (README, docs/lots/LOT-*, contrat, parité, memory-bank) après un changement de code ou d'exploitation.
---

# Workflow Docs Updater Plus

## Quand l'utiliser

- Après un changement de comportement, de configuration, de contrat JSON/CSV,
  de route HTTP, de verrou ou de procédure d'exploitation.
- Après une validation de parité ou une bascule de backend.
- Pour aligner `README.md`, `docs/guide/`, `docs/pipeline/`, `docs/crates/`,
  `docs/architecture/API-HTTP.md`, `docs/exploitation/`, `docs/lots/LOT-*.md`,
  `parity/DRIFT.md`, `AGENTS.md` et `memory-bank/`.
- Note : `docs/guide/`, `docs/pipeline/`, `docs/crates/`,
  `docs/architecture/API-HTTP.md` et
  `docs/exploitation/{SECURITE,MONITORING,TESTS-ET-PARITE}.md` décrivent l'état
  **courant** ; `docs/lots/LOT-*.md` et
  `docs/architecture/CONTRAT-ENVIRONNEMENT.md` sont des bilans/contrats figés
  (à ne pas réécrire comme documentation vivante).
- Pour ajouter une décision durable dans `memory-bank/decisionLog.md`.
- Pour localiser un document, commencer par `docs/README.md` (index,
  taxonomie et table de correspondance).

## Sources de vérité

1. **Le code** (`crates/`, `scripts/`, `config/`) : comportement réel.
2. **Les mesures** (`parity/`, `docs/validation/VALIDATION-*.md`) : ce qui a été vérifié.
3. **Les docs existantes** : ce qui est promis.
4. **La memory-bank** : l'état et les décisions récentes.

En cas de conflit, le code et les mesures priment ; citer les deux et demander
arbitrage si le contrat est ambigu.

## Processus recommandé

### 1. Collecter le contexte

- Lire `/home/kidpixel/workflow-rs/memory-bank/activeContext.md` et
  `/home/kidpixel/workflow-rs/memory-bank/progress.md`.
- Lire les `docs/lots/LOT-*.md` concernés.
- Inspecter le code réel : `rg`, `cargo metadata`, `cargo tree`, `wc -l`.
- Vérifier les commandes et chemins cités.

### 2. Identifier les docs impactées

| Changement | Docs à mettre à jour |
| --- | --- |
| Démarrage / dev / CLI | `docs/guide/{demarrage,architecture,developpement,cli}.md`, `README.md` |
| Config TOML | `README.md`, fiche `docs/pipeline/` ou `docs/crates/` concernée (`config/env.map.toml` gelé) |
| STEP1 → STEP8 / post / QA | `docs/pipeline/00-vue-ensemble.md`, fiche `docs/pipeline/NN-*.md` concernée, `parity/DRIFT.md` (et nouveau `LOT-*` ou erratum seulement si nouvelle validation) |
| Serveur / routes HTTP | `docs/architecture/API-HTTP.md`, `docs/crates/workflow-server.md` (`CONTRAT-ENVIRONNEMENT.md` reste historique) |
| Frontend Vuexy | `docs/crates/frontend-web.md`, `assets/web/README.md` |
| Ingestion / `email_proxy` | `docs/crates/workflow-ingest.md`, `docs/architecture/CONTRAT-EMAIL-PROXY.md`, `docs/pipeline/09-post-step8.md` |
| Coral Edge TPU / verrou | `docs/crates/workflow-tpu.md`, `docs/pipeline/{03-step3-audio,04-step4-tracking}.md` |
| Sécurité / monitoring / tests | `docs/exploitation/{SECURITE,MONITORING,TESTS-ET-PARITE}.md` |
| Bascule / exposition publique | `docs/exploitation/SWITCH-PUBLIC.md`, `docs/exploitation/SECURITE.md` (`SYNC-BACKENDS.md` historique) |
| Rétention | `docs/exploitation/RETENTION.md` |
| Parité | `docs/exploitation/TESTS-ET-PARITE.md`, `parity/DRIFT.md`, `parity/BASELINE.md`, `parity/README.md` |
| Agents | `AGENTS.md`, `.agents/rules/`, `.agents/skills/`, `memory-bank/` |

### 3. Rédiger

- Respecter le format existant (tableaux, sections numérotées, français).
- Expliquer le **pourquoi**, pas seulement le **comment**.
- Documenter les variables, commandes, fichiers et limites.
- Ne pas promettre un comportement non testé.
- Pour un écart legacy, renvoyer vers `parity/DRIFT.md` (D-xxx).
- Pour une décision durable, ajouter une entrée datée dans
  `memory-bank/decisionLog.md`.

### 4. Vérifications croisées

- [ ] Les commandes citées existent (`--help`, `cargo run ... --help`).
- [ ] Les chemins cités existent.
- [ ] Les noms d'étapes et de crates sont exacts.
- [ ] Les chiffres (tests, URL, archives, hash) sont à jour.
- [ ] Les contrats JSON/CSV/HTTP ne sont pas contredits.
- [ ] `AGENTS.md` et `README.md` ne se contredisent pas.
- [ ] La memory-bank reflète l'état réel.

### 5. Finaliser

- Mettre à jour la memory-bank avec les deltas de la session.
- Lancer `cargo fmt --check` et `git diff --check`.
- Vérifier qu'aucun fichier de production (`runtime/`, `/mnt/cache`) n'a été
  modifié.

## Checkpoints de rédaction

Avant :

- [ ] TL;DR ou résumé en tête si le document est long.
- [ ] Public cible identifié (opérateur, développeur, agent).

Pendant :

- [ ] Tableaux de trade-offs si plusieurs options.
- [ ] Exemples de commandes copiables.
- [ ] Limites et rollback explicites.

Après :

- [ ] Pas de style « IA » (phrases creuses, listes sans contenu).
- [ ] Ponctuation naturelle (éviter ` - ` comme séparateur).
- [ ] Relecture des liens et des chemins.

## Références

- `.agents/skills/documentation/SKILL.md`
- `README.md`
- `AGENTS.md`
- `docs/README.md`
- `docs/architecture/API-HTTP.md`
- `docs/architecture/CONTRAT-ENVIRONNEMENT.md` (historique)
- `parity/DRIFT.md`
- `memory-bank/`
- `resources/docs_sync_checklist.md`
