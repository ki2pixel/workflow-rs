# Checklist de synchronisation documentaire — workflow-rs

## 1. Périmètre

- [ ] `README.md` : état des lots, commandes, prérequis, liens.
- [ ] `AGENTS.md` : layout, commandes, safety rails, conventions.
- [ ] `docs/README.md` : index (couches Vivante / Preuves), taxonomie et table de correspondance.
- [ ] `docs/guide/{demarrage,architecture,developpement,cli}.md` : guide courant, CLI et architecture workspace.
- [ ] `docs/pipeline/{00-vue-ensemble,01-step1-extraction..10-qa}.md` : fiches vivantes STEP1–STEP8, post-STEP8 et QA.
- [ ] `docs/crates/*.md` : cartes par crate et frontend Vuexy (`assets/web`).
- [ ] `docs/architecture/API-HTTP.md` : routes Axum actuelles (`:5019`).
- [ ] `docs/architecture/CONTRAT-ENVIRONNEMENT.md` : contrat historique de parité (figé).
- [ ] `docs/exploitation/{SECURITE,MONITORING,TESTS-ET-PARITE}.md` : exploitation consolidée.
- [ ] `docs/lots/LOT-*.md` : bilans de lot figés (bandeau présent, ne pas réécrire comme doc vivante).
- [ ] `docs/exploitation/SYNC-BACKENDS.md` : archive historique (D-086).
- [ ] `docs/exploitation/SWITCH-PUBLIC.md` : bascule et rollback.
- [ ] `docs/exploitation/RETENTION.md` : rétention.
- [ ] `docs/validation/VALIDATION-STEP1-8.md` : validation de bout en bout.
- [ ] `parity/DRIFT.md` : écarts et décisions D-xxx.
- [ ] `parity/BASELINE.md` : mesures de référence.
- [ ] `.agents/` : règles, skills, workflows.
- [ ] `memory-bank/` : état, décisions, progrès.

## 2. Vérifications de cohérence

- [ ] Les 8 étapes sont nommées STEP1…STEP8 partout.
- [ ] Le port Rust est 5019 (D-089) ; le legacy Python est archivé (D-086).
- [ ] `workflow-cli` est l'unique entrée des étapes.
- [ ] `runtime/` est la racine Rust ; `/mnt/cache` est la sortie finalisée.
- [ ] Le verrou Rust suit `hardware.lock_path` (défaut `$XDG_RUNTIME_DIR/workflow-rs-hw.lock` ou `/run/user/$UID/workflow-rs-hw.lock`).
- [ ] Le webhook est actif sur le seul backend Rust.
- [ ] D-002 (sans audio), D-004 (CSV/audio requis), D-016 (extensions STEP1),
      D-022 (Windows/CEP) sont cohérents.
- [ ] Les chiffres de tests/parité/validation sont à jour.

## 3. Commandes à vérifier

```sh
cargo run -p workflow-cli -- --help
cargo run -p workflow-cli -- step1 --help
cargo run -p workflow-cli -- step2 --help
cargo run -p workflow-cli -- step3 --help
cargo run -p workflow-cli -- step4 --help
cargo run -p workflow-cli -- step5 --help
cargo run -p workflow-cli -- step6 --help
cargo run -p workflow-cli -- step7 --help
cargo run -p workflow-cli -- step8 --help
cargo run -p workflow-cli -- post --help
cargo run -p workflow-cli -- qa --help
cargo run -p workflow-cli -- email --help
cargo run -p workflow-cli -- retention --help
cargo run -p workflow-cli -- history --help
cargo run -p workflow-cli -- webhook --help
```

## 4. Liens et chemins

- [ ] Les liens relatifs pointent vers des fichiers existants.
- [ ] Les chemins absolus sont ceux de la machine de production.
- [ ] Les exemples sous `/tmp/opencode` ne sont pas présentés comme production.
- [ ] Les secrets ne sont jamais cités.

## 5. Memory-bank

- [ ] `activeContext.md` reflète la dernière session.
- [ ] `progress.md` contient les deltas et les prochaines actions.
- [ ] `decisionLog.md` contient les décisions durables.
- [ ] `systemPatterns.md` contient les nouveaux patrons.
- [ ] `productContext.md` reste stable sauf changement de périmètre.

## 6. Finalisation

- [ ] `git diff --check`.
- [ ] `cargo fmt --check`.
- [ ] `cargo test --workspace` si du code a changé.
- [ ] Aucun fichier `runtime/` ou `/mnt/cache` modifié.
- [ ] Commit `docs(scope): ...` en anglais.
