# Suivi de progression

## Statut actuel

| Composant | État au 2026-12-23 | Référence |
| --- | --- | --- |
| Pipeline STEP1 → STEP8 | Huit étapes portées et validées ; STEP1 conformise toute vidéo non préservée en 1920×1080 (4K/720p redimensionnés, D-088) ; STEP7 publie et archive, STEP8 est headless (`effectcraft-cli`, D-081). | `docs/lots/LOT-*.md`, `parity/DRIFT.md` |
| Post-traitement A5/A6/A7 | A5/A6 en production depuis D-032 ; A7 résout les missions, la banque centrale, le masque QA MOV (D-064 → D-067) et reprend un asset local corrompu sur la banque (D-069). Garde-fous Corpus 4 activés (D-083) : fallback A7 (préfixes régie + matching flou `b6ec066`), natif A1, prior 66 Minutes, triage A2 et priors UJUD/Marseillais. Depuis D-090, un numéro de lot réutilisé est départagé par le titre de la vidéo (A7 et `SdmTemplateIndex`), jamais par récence. Brut jamais modifié ; `_assist.ecproj` publié hors `--report-only`. | `docs/lots/LOT-9-POST-STEP8.md`, `docs/lots/LOT-12*.md`, D-083, D-090 |
| Bypass SDM/LPHDF | Bascule directe opt-in pour les profils 1920×1080 25 fps H.264 ; préfixes `M6 - SDM - `, `SDM - ` et `W9 - LPHDF` ; depuis D-080, une mission non ambiguë demandant exclusivement `sdm.png` déclenche aussi le template sans préfixe (lot 216) ; depuis D-090, un lot réutilisé est départagé par le titre. | D-034, D-035, D-061, D-080, D-090 |
| Ingestion | Webhook Rust, normalisation d'URL, historique SQLite, téléchargements R2/Dropbox ; moniteur Rust unique (legacy archivé, D-086). Audit P1 remédié (D-070) : anti-SSRF sur IP littérales et redirections, `parking_lot`, SQLite hors workers Tokio, `fsync` des archives. Audit P2/P3 remédié (D-071) : chemins dérivés de `paths.base`, purge d'orphelins ciblée, PID du verrou. | `docs/lots/LOT-8-INGESTION.md`, `docs/validation/audits/2026-11-16-audit-backend-rust.md` |
| Serveur `:5019` | axum, une étape à la fois (409), arrêt `stopping` puis SIGTERM/SIGKILL, progression temps réel STEP3 (`YAMNET_PROGRESS`/`ECAPA_PROGRESS`), UI Vuexy v10.11.1 (`D-084`, `D-085`) ; backend Rust unique, legacy Python archivé (D-086) ; port `5019` (Bitwarden `Icons` sur `5004`), `bind` avant webhook et `source_step1` vérifié (D-089). | `docs/lots/LOT-5-ORCHESTRATOR.md`, `assets/web/README.md`, D-089 |
| QA read-only | Schéma `1.5.0`, cache 13 (sidecar de mission résolu et références hachées sans chemin absolu), masque des `.mov` alpha (12–24 frames), DINOv2 actif par défaut (opt-out), Stage 0 corrigé (sonde unique, `template_a6` actif + D-080, `mission_overlays`, gel séquentiel). | D-049, D-051, D-067, D-093 |
| Parité | STEP2/3/4 à `1e-6`, shadow `162/162`, CSV/JSON contractuels préservés. | `parity/DRIFT.md`, `docs/validation/VALIDATION-STEP1-8.md` |
| Tests et outillage | 904 tests listés (902 exécutés + 2 ignorés), `fmt`, `clippy -D warnings` et build release verts ; pas de CI. | `AGENTS.md` |
| Standards agents | `codingstandards.md`, `pipeline-standards.md` et `test-strategy.md` alignés sur `template`, `post/`, `qa/`, `vision/`, les sous-commandes CLI, `D-062` → `D-093` et 904 tests. | D-072, D-073, D-086, D-088, D-089, D-090, D-093 |

- Backend de production : Rust `:5019` headless via `scripts/switch-rust.sh` ;
  interface web Vuexy `assets/web` uniquement (D-028, D-085).
- Webhook activé dans la configuration depuis le 2026-10-23 ; il ne tourne que
  si le serveur est démarré.
- Verrou matériel : `hardware.lock_path` (défaut `/run/user/$UID/workflow-rs-hw.lock`) ; runtime `runtime/`, sortie
  finalisée `/mnt/cache`.
- Aucune tâche active.
- [2026-12-22 21:13:00] - Réorganisation de `docs/` — Vague 3 :
  bandeaux « bilan figé » sur les 21 `docs/lots/*.md`, alignement de `AGENTS.md` et `workflow-docs-updater-plus` (`SKILL.md` + `docs_sync_checklist.md`), commentaires `//!` sur les 8 crates. 0 ref cassée, `git diff --check`, `cargo doc --workspace --no-deps` (`-D warnings`), `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` et `cargo test --workspace` (728 passés, 0 échec, 2 ignorés) verts.
- [2026-12-22 21:10:00] - Réorganisation de `docs/` (Vagues 1 et 2) :
  25 nouvelles fiches vivantes Rust créées (`docs/guide/`, `docs/pipeline/` `00`→`10`, `docs/crates/`, `docs/architecture/API-HTTP.md`, `docs/exploitation/{SECURITE,MONITORING,TESTS-ET-PARITE}.md`), `docs/README.md` structuré en deux couches (Vivante / Preuves & historique) et bandeau ajouté à `CONTRAT-ENVIRONNEMENT.md` ; `docs/lots/`, `crates/`, `config/config.toml`, `runtime/` et `/mnt/cache` intacts. 0 lien cassé, `git diff --check`, `config check` et `cargo fmt --check` verts.
- [2026-12-22 19:10:00] - Missions A7/A6 sur numéro de lot réutilisé (D-090) :
  `a7::select_mission` retient la seule mission du lot qui mentionne la vidéo
  (fenêtre temporelle du projet en filtre secondaire, sinon `review
  ambiguous_lot`, jamais la plus récente) ; `SdmTemplateIndex` exige un match
  unique `(lot, titre)`. Lot 287 rejoué sur copie `/tmp/opencode/repro287` :
  `recadrage_lot_287_20261222` retenue, `qvema.png` statique `0–106.44 s`,
  42 calques, audit `pass` ; 730 tests listés (728 passés + 2 ignorés),
  `fmt`, `clippy -D warnings` et build release verts ; `/mnt/cache` et
  `runtime/` non modifiés.
- [2026-12-22 12:43:30] - Port `5019` et correctifs de démarrage (D-089) :
  passage `5004` → `5019` dans `config/config.toml`, `ServerConfig::default`,
  `scripts/start-rust.sh` et `scripts/switch-rust.sh` (conflit avec Bitwarden
  `Icons` sur `5004`) ; `bind_listener` avant `spawn_monitor()` et sortie
  `source_step1` dans `workflow-server --check` consommée par
  `switch-rust.sh`. `bash -n`, `fmt`, `clippy -D warnings`,
  `cargo test --workspace` (724 passés, 2 ignorés), build release et
  `switch-rust.sh check` verts (`port: 5019`, `source STEP1` OK).
- [2026-12-22 00:42:00] - Synchronisation documentaire (`/docs-updater`) :
  audit complet (8 crates, 69 324 lignes Rust, `clippy -D warnings` vert,
  725 tests listés / 723 exécutés + 2 ignorés, 188 clés TOML dans 8 sections,
  `effectcraft-cli 0.27.0`, 0 lien Markdown cassé) et alignement de
  `README.md`, `AGENTS.md`, `docs/README.md`, `CONTRAT-ENVIRONNEMENT.md`
  (`1.13`, section `[email_proxy]`), `LOT-{1-STEP8,2,3,4,5,7,8}.md`,
  `.agents/skills/{workflow-operator,workflow-docs-updater-plus,pipeline-diagnostics}`,
  `.agents/workflows/enhance_complex.md` et
  `.agents/rules/prompt-injection-guard.md` sur D-086/D-087/D-088 et les vrais
  chiffres. Aucun changement de code ni de production.
- [2026-12-21] - Profil STEP1 1920×1080 (D-088) : sonde `width,height`,
  conformité exacte 1920×1080, filtre `scale=1920:1080:flags=lanczos` dans la
  passe unique GPU/CPU, avertissement artefacts aval, rattrapage
  `step1 normalize-only` sans `--force`. Validation sur copies `/tmp` des trois
  exemples 4K (3/3 en 42,1 s, sorties 1920×1080 25 fps H.264 AAC, tailles
  divisées par ~9–10, second passage 3 ignorées), 720p synthétique agrandi en
  1920×1080, témoin 1080p identique au md5 ; contrôle STEP4 10 s : 4K
  4,83 s / 1,58 Go RSS contre 1080p 2,44 s / 458 Mo ; 38 tests STEP1, suite
  workspace 725 tests listés (723 passés + 2 ignorés), `fmt`/`clippy`/build
  release verts.
- [2026-12-21] - Optimisation performance post-STEP8 (D-087) : A1 `cropdetect`
  parallèles, frames OCR parallèles et préchargées, sessions OCR persistantes
  (partagées entre dossiers), OCR CUDA optionnel via le runtime du venv
  TransNet avec repli CPU, scan A2 accéléré (`a2_band_threads = 64`, médiane
  parallèle) et recouvrement A1/OCR (`overlap_stages`). Sur copies des lots
  237/264/266/271/273 : somme murale 91,8 s → 28,2 s, CPU `user` 451,7 →
  442,5 s, parité JSON et `.ecproj` stricte ; `config/config.toml` activé,
  `docs/lots/LOT-9-POST-STEP8.md` et contrat d'environnement mis à jour,
  `fmt`/`clippy`/`cargo test --workspace`/build release verts.
- [2026-12-21] - Décommissionnement du legacy Python (D-086) : archive
  `/home/kidpixel/workflow_mediapipe.zip` vérifiée (29 142 entrées) puis
  suppression de `/home/kidpixel/workflow_mediapipe` et du raccourci
  `~/Bureau/Legacy_Workflow.desktop` ; retrait de `workflow-sync`,
  `workflow-cli sync`, `[legacy]`, `scripts/sync-backends.sh`, de la synchro au
  démarrage de `start-rust.sh` et des sondes/rollbacks `:5003` de
  `switch-rust.sh` ; `steps.step3.onnxruntime` pointe vers
  `vendor/libonnxruntime.so.1.23.2` ; `history import` conservé ; outillage
  parity/validation gelé et documenté ; suite workspace 715 tests listés
  (713 passés + 2 ignorés), `fmt`, `clippy -D warnings`, build release et
  `config check` verts.
- [2026-12-19 22:31:00] - Reconstruction complète via `uv` (`CPython 3.11.14`)
  de `/mnt/venv_ext4/transnet_cv5_env` (4,4 Go, 29/29 paquets applicatifs
  exacts) et `/mnt/venv_ext4/env` (370 Mo, 182/182 paquets + `pbr==7.1.3` +
  `setuptools==81.0.0`) après upgrade Ubuntu 22.04 → 24.04.5 LTS ; backups hors
  `/mnt/venv_ext4/` supprimés après validation (freezes 32 Ko conservés).
  Chemins `python3.10` → `python3.11` alignés dans `config/config.toml`,
  `scripts/pilot-b2-logo-detector.py`, `tools/parity/parity.py` (repli
  `python3.10` conservé), `yolo_bench.rs`, skills et `LOT-2-STEP2.md`.
  Validé par `pip check`, inférence CUDA Python, `config check`, `cargo fmt`,
  `cargo clippy -D warnings`, `cargo test --workspace` (742 passés, 2 ignorés)
  et STEP2 réelle sur `237 Camille` (21 scènes, 2 484 trames, 3,59 s, CSV
  `\r\n` strict). Legacy `workflow_mediapipe` non modifié.
- [2026-11-28 22:42:00] - Synchronisation documentaire complète (`/docs-updater`) :
  alignement de `README.md`, `AGENTS.md`, `docs/README.md`,
  `CONTRAT-ENVIRONNEMENT.md` (`1.11`), `parity/DRIFT.md`, `LOT-{1,4,5,9,12}*.md`,
  `SPEC-RUST-CORPUS4-POST-STEP8.md`, `SWITCH-PUBLIC.md`, `SYNC-BACKENDS.md`,
  règles/skills `.agents/` et `memory-bank/` sur 744 tests (742 + 2 ignorés),
  `184` clés TOML, `D-070` → `D-085` et la progression STEP3.
- [2026-11-28 22:21:30] - Correctifs logs (`0 échec(s)`/`Succès:`) et
  progression temps réel STEP3 (`YAMNET_PROGRESS` + `ECAPA_PROGRESS` +
  `INTERNAL_PROGRESS` monotone, `uiUpdater.js` multi-vidéos) ; suite complète
  `cargo fmt/clippy`, `cargo test --workspace` (742 passés, 2 ignorés),
  `cargo build --release` et vérification Playwright Brave E2E réussies.
- [2026-11-28 22:00:30] - Refonte visuelle frontend Vuexy v10.11.1 (D-085) —
  layout 2 colonnes sans sidebar (`layout-without-menu`), Bootstrap 5.3.5 sans
  `eval`, sous-ensemble Tabler hors-ligne, mode sombre par défaut + mode clair,
  exposition Disque/GPU/Webhook ; validé par Playwright Brave headless,
  `node --check`, CSP, `cargo fmt/clippy`, `cargo test --workspace` (737
  passés, 2 ignorés) et `cargo build --release`.
- 2026-11-26 : Correctif du gel de l'overlay de logs pendant une STEP (D-084) — la référence de focus du popup quitte `AppState` pour une variable de module dans `popupManager.js`, et `findStateChanges()` (`main.js`) ne parcourt plus que les objets simples avec garde de cycles. Validation statique, harnais Node temporaire et tests de rendu Minijinja verts ; validation visuelle navigateur à faire. Aucun changement backend ni legacy.
- 2026-11-22 : Activation production des garde-fous Corpus 4 (D-083) — les cinq drapeaux sont actifs dans `config/config.toml` (`a7_global_fallback`, `a1_native_ambiguous_guard`, `a1_66m_prior`, `a2_review_triage`, priors `"Un Jour Un Doc"` et `"Les Marseillais"`). Backfill `email sync --limit 200` : 104 missions (lots 2–367, lot 115 présent). Canaries production : A7 4/4 (278/327/379/116, ce dernier applique `lmf.png`), A1 34/34 revues de garde sur `363`, 58/58 applies conservés sur `361`, 3/3 rétrogradés `66 Minutes` sur `101`, A2 UJUD 2 applies `review_banner_apply` et 280 `review_only` non noopé ; 279 *C'est la famille* préservé. Build release serveur/CLI et `switch-rust.sh check` verts.
- 2026-11-22 : Correctifs A7/A2 et reprise du déploiement Corpus 4 (D-082) — normalisation des préfixes broadcast (`M6 - `, `W9 - `, etc.) et matching flou Dice ≥ 0,75 / Jaccard ≥ 0,60 dans `a7.rs` ; prior d'émission A2 exécuté avant le triage, `review_only` marqué et protégé du triage dans `a2.rs` ; résolution d'émission en cascade (source → stem → mission → PNG `docs/` unique, fail-closed) dans `run.rs`. Canaries : 278/327/379/116 A7 verts (116 applique `lmf.png` du lot 115), 31 UJUD avec `review_banner_apply`, 280 Les Marseillais avec `review_only` ; 279 reclassé *C'est la famille* (calque et logo source). Validation : 221 tests `post::`, 739 tests workspace listés (737 exécutés + 2 ignorés), `fmt`, clippy et build release verts.
- 2026-11-22 : Audit et validation des garde-fous Corpus 4 post-STEP8 (D-082) — audit complet du commit `7ae1375` introduisant les correctifs optionnels (*opt-in*) pour A1, A2 et A7. Non-régression par défaut vérifiée (drapeaux `false`, table de priors vide, `match_source` conditionné au drapeau). Corrections appliquées : fallback A7 fail-closed (`received_at` prioritaire, rejet des dates absentes/invalides, désactivation si `mtime` indisponible), natif A1 non rejoué et non réécrit par le garde-fou, triage A2 avec revérification OCR structurée, `review_only` prioritaire sur `review_banner_apply`. Validation : 214 tests `post::`, 29 tests `config::`, 732 tests workspace listés (730 exécutés + 2 ignorés), `cargo fmt`, `clippy -D warnings` et build release verts. Stratégie de déploiement en 3 phases maintenue, sous réserve du rejeu du détecteur natif exact sur les 93 segments A1.
- 2026-11-19 : correctif STEP8 `URIError` et erreur CLI (D-081) — le CSV
  `… 92% …` de `/mnt/cache/122 Camille` levait une `URIError` dans
  `findMatchingCsv` (`decodeURI` non protégé), puis l'objet
  `{"error": "… (step 1)"}` de `effectcraft-cli` était confondu avec un refus
  de `scripting.allowScriptsWriteFiles`, empêchant le rapport. `safeDecodeURI`
  et un repli sur le nom brut corrigent l'appariement ; `run_cli` distingue
  l'étape 0 (bloquante) de l'étape 1 (rapport d'échec) ; le driver publie
  `MS_BATCH_RESULT` via `$.writeln`. Reprise ciblée : 5/5 bruts et 5/5
  `_assist.ecproj`, `step8_run_20261119_213656.json` avec `success: true`,
  `cli_return_code: 0`, aucun `URIError`. Suite workspace 706 listés
  (704 exécutés + 2 ignorés), `fmt`, clippy et build release verts.
- 2026-11-16 : template SDM par mission (D-080) — lot 216 livré sans préfixe
  `SDM - ` mais avec `sdm.png` dans la mission unique. `SdmTemplateIndex`
  (workflow-core) indexe les couples lot/vidéo éligibles ; `Bypass` et A6 le
  consultent, STEP2 synchronise le cache une fois, STEP3–STEP7 le relisent.
  `mission_template = true` en production ; `template.trigger` et
  `template.mission` sont additifs, `template.prefix` reste vide. Repli strict
  sur le nommage si mission absente, ambiguë, multiple ou hors profil.
- 2026-11-16 : audit frontend Rust, Correctif 6 (AUD-FE-10, AUD-FE-12,
  D-079) — `#logs-column-global` porte `role="dialog"`, `aria-modal="true"` et
  `aria-labelledby="log-panel-title"`, sans modification de `popupManager.js`
  ni de `uiUpdater.js`. `layout.css` perd les règles mortes de
  `.local-downloads-section` et le grid compact `.steps-column` ;
  `controls.css` perd les règles écrasées de `#run-all-steps-button`.
  `components/downloads.css`, `components/steps.css` et
  `components/workflow-buttons.css` deviennent les sources uniques, avec
  `transition: opacity` (mode compact) et `min-height: var(--touch-target-min)`
  déplacées pour conserver les styles calculés. A/B Firefox 158 headless à
  1400 px et 700 px : styles et tailles identiques, seuls quatre longhands grid
  inertes diffèrent sous `display: flex` ; `tinycss2` 0 erreur, assertions ARIA
  dans le test de rendu Minijinja, tests serveur ciblés,
  `cargo test --workspace` (689 listés, 687 exécutés + 2 ignorés), `fmt`,
  clippy et `git diff --check` verts. Les douze constats AUD-FE-01 → AUD-FE-12
  sont clos.
- 2026-11-16 : audit frontend Rust, Correctif 5 (AUD-FE-07, AUD-FE-09,
  AUD-FE-11, D-078) — `WorkerManager` résout `null` sur une réponse périmée
  (chemin Worker et fallback synchrone) au lieu de rejeter, donc
  `unhandledrejection` n'affiche plus d'erreur pendant les rafraîchissements
  rapides de logs ; `destroy()` est attaché à `beforeunload` ;
  `updateSpecificLogUI`/`updateMainLogOutputUI` ignorent `null`. Les sept
  imports de `PollingManager.js` perdent le suffixe `?v=20261025a` (Axum force
  déjà la revalidation). L'aperçu CSV affiche les huit étapes canoniques et
  « étapes 1-8 ». `node --check` sur neuf modules, harnais Node 6/6 et 5/5,
  tests serveur ciblés, `cargo test --workspace`, `fmt`, clippy et
  `git diff --check` verts ; contrats HTTP/JSON/CSV et zéro-build inchangés.
- 2026-11-16 : audit frontend Rust, Correctif 4 (AUD-FE-08, D-077) — les six
  `box-shadow` de `steps.css` (survol, focus, sélection, statut `running`) et
  de `csv-workflow-prompt.css` (`.workflow-launch-btn` et son survol) passent
  de `rgba(var(--*-rgb), <alpha>)` à `rgb(var(--*-rgb) / <alpha>)`. La première
  forme se résout en `rgba(121 134 203, 0.3)`, invalide en CSS Color 4 et donc
  ignorée par le moteur ; les ombres sont désormais rendues. Aucune valeur
  d'alpha, aucun sélecteur, aucun contrat HTTP/JSON/CSV modifié, aucun
  préprocesseur ajouté. `grep` résiduel vide, `tinycss2` sans erreur, A/B
  Chromium sur les six déclarations, tests serveur ciblés,
  `cargo test --workspace`, `fmt` et clippy verts.
- 2026-11-16 : audit frontend Rust, Correctif 3 (AUD-FE-03, AUD-FE-04,
  AUD-FE-11, D-076) — `subscribeToProperty()` compare via `_areValuesEqual`
  (fin des notifications de `csvDownloads` à chaque tick `processInfo`) ;
  `getStateProperty()` clone profondément les lectures, avec préservation des
  références hôtes (nœud DOM du focus) ; `reset()` remplace l'état complet et
  vide réellement `processInfo`, `stepTimers` et `pollingIntervals`, avec 11
  clés `ui` et `theme: 'dark-pro'`. Harnais Node 15/15, `node --check`, tests
  serveur ciblés, `cargo test --workspace`, `fmt` et clippy verts ; contrats
  HTTP/JSON/CSV et architecture zéro-build inchangés.
- 2026-11-16 : audit frontend Rust, Correctif 2 (AUD-FE-02, AUD-FE-05,
  D-075) — `generatePerformanceReport()` appelle `errorHandler.getErrorStats()`
  (fin du `TypeError` périodique) ; `perf-memory-usage`,
  `perf-periodic-reporting` et `perf-optimizer-stats` passent
  `{ pauseWhenHidden: true }` ; `sendPerformanceReport()` utilise
  `this.originalFetch` et transporte `X-Worker-Token`, donc la télémétrie ne
  pollue plus `metrics.apiCalls`. Payload et handler serveur inchangés ; tests
  serveur ciblés, `cargo test --workspace`, `fmt` et clippy verts.
- 2026-11-16 : audit frontend Rust, Correctif 1 (AUD-FE-01, AUD-FE-06,
  D-074) — `DOMUpdateUtils.escapeHtml` échappe `&`, `<`, `>`, `"` et `'` par
  remplacements de chaînes sans allocation DOM ; `handleStepFailure` échappe
  `errorMessage` avant `updateMainLogOutputUI`. Aucun changement des sélecteurs
  DOM ni des contrats HTTP/JSON/CSV, aucune dépendance Node/npm. Tests serveur
  ciblés, `cargo test --workspace`, `fmt` et clippy verts.
- 2026-11-16 : alignement du standard de codage (D-072) — §2 structure des
  crates et sous-commandes, §3 `thiserror`/`anyhow` et sorties contractuelles,
  §4/§8 isolation `paths.base` et exposition réseau, §5 template direct,
  post-traitement A1–A7 et QA read-only. Aucun changement de comportement ni
  fichier de production modifié ; seuls des commentaires de module ont été
  alignés. `fmt`, clippy et 689 tests listés (687 + 2 ignorés) verts.
- 2026-11-16 : remédiation des constats P2/P3 de l'audit backend Rust (D-071) —
  parseur UTF-8 par caractères, chemins dérivés de `paths.base` (isolation
  complète par `WORKFLOW_PATHS_BASE`), purge d'orphelins ciblée, PID dans
  `HardwareLock`, runtime Tokio `current_thread` et `HashSet` dans le CLI,
  `secret_key` exigée avec `allow_remote = true`. Suite workspace : 689 tests
  listés (687 exécutés + 2 ignorés), 0 échec.
- 2026-11-16 : remédiation des constats P1 de l'audit backend Rust (D-070) —
  anti-SSRF sur IP littérales et chaîne de redirections, `parking_lot::Mutex`
  sans empoisonnement, SQLite déporté hors des workers Tokio dans
  `EmailProxyClient::sync`, `sync_all`/`sync_parent` des archives. Suite
  workspace : 678 tests listés (676 exécutés + 2 ignorés), 0 échec.
- 2026-11-16 : synchronisation documentaire post-D-069 (contrat `1.9`,
  `docs/README.md`, `activeContext` et ce fichier) ; aucun changement de code,
  de configuration ou de production.

## Synthèse des Lots

| Lot | Période | Livrable | Documentation | Décision |
| --- | --- | --- | --- | --- |
| 1 | 2026-10-22 | STEP5/6/7/8, bridge AE, shadow | `LOT-1-STEP5.md` … `LOT-1-SHADOW.md` | D-001 → D-027 (écarts) |
| 2 | 2026-10-22 | STEP2 TransNetV2 ONNX CUDA | `LOT-2-STEP2.md` | D-009, D-011 |
| 3 | 2026-10-22 | STEP4 tracking Coral | `LOT-3-STEP4.md` | D-004, D-008 |
| 4 | 2026-10-22 | STEP3 audio YAMNet/ECAPA/AHC | `LOT-4-STEP3.md` | D-002, D-003 |
| 5 | 2026-10-23 | Serveur axum `:5004`, séquence, arrêt | `LOT-5-ORCHESTRATOR.md` | D-013, D-025, D-027 |
| 6 | 2026-10-23 | STEP1 extraction et normalisation | `LOT-6-STEP1.md` | D-016, D-017 |
| 7 | 2026-10-23 | Intégration STEP2 → STEP8 | `LOT-7-INTEGRATION.md` | D-023, D-026 |
| 8 | 2026-10-23 | Ingestion webhook, SQLite, R2/Dropbox | `LOT-8-INGESTION.md` | D-018 → D-021 |
| 9 | 2026-10-27 → 2026-11-09 | Post-traitement A5/A6, bypass, multi-préfixes | `LOT-9-POST-STEP8.md` | D-030 → D-035, D-050, D-061 |
| 10 | 2026-10-30 → 2026-11-02 | QA read-only, Stage 0/1, DINOv2 | `LOT-10-QA.md` | D-036 → D-049 |
| 11 | 2026-11-11 | Veto latéral A1 (pillarbox) | `LOT-11-A1-VETO-LATERAL.md` | D-063 |
| 12 | 2026-11-12 | Logos de mission A7 | `LOT-12-A7-MISSIONS.md` | D-064 |
| 12.1 | 2026-11-12 | Parseur, alias, `tail_overlay` | `LOT-12.1-PARSEUR-ALIAS-TAIL.md` | D-065 |
| 12.2 | 2026-11-12 → 2026-11-13 | Banque centrale de repli A7, reprise sur asset local corrompu (D-069) | `LOT-12.2-BANQUE-CENTRALE.md` | D-066, D-069 |
| 12.3 | 2026-11-12 | Benchmark, masque QA MOV, canari | `LOT-12.3-BENCHMARK-QA-MOV.md` | D-067 |

Études hors lots : YOLO/ONNX B0 → B2.1 (`docs/etudes/ETUDE-YOLO-ONNX-A2.md`,
D-060/D-061), corpus 248 (`docs/etudes/ETUDE-CORPUS-248-POST-STEP8.md`,
D-062/D-063), VS letterbox A1 (`docs/etudes/ETUDE-VSLETTERBOX-A1.md`, D-058),
Grounding DINO (`docs/etudes/ETUDE-GROUNDING-DINO-A2.md`, D-060).

## Prochaines étapes

1. **D-024** : diagnostiquer l'écart STEP4 Python sur `153 Camille` (4 977
   objets contre 11 853) sans modifier la production ; ne pas utiliser
   `--prefer-raw` sur ce projet.
2. **Bascule publique** : installer le reverse proxy (aucun nginx/caddy/
   cloudflared) après lecture de `docs/exploitation/SWITCH-PUBLIC.md`.
3. **Surveillance** : suivre le moniteur webhook, les téléchargements et
   `history stats` après quelques jours d'activité.
4. **A5/A6** : exposer `review.json` en lecture seule dans l'UI, recalibrer
   A3/A4 et traiter les 179/287 références manquantes.
5. **QA logos** : faire signer les 12 labels dev et valider DINOv2 sur des
   logos inconnus et des masques partiels avant activation par défaut.
6. **D-056** : décider de l'activation de R2 (`a1_defer_on_a3`) et R6
   (`a3_relaxed_gap`) ou les laisser opt-in.
7. **Documentation** : maintenir `README.md`, `docs/README.md`,
   `docs/lots/LOT-*.md`, `CONTRAT-ENVIRONNEMENT.md`, `parity/DRIFT.md` et la
   memory-bank ; les archives restent en lecture seule.

## Historique et archives

- [Archives de progression (octobre 2026)](file:///home/kidpixel/workflow-rs/memory-bank/archives/progress-archive-2026-10.md)
  (`memory-bank/archives/progress-archive-2026-10.md`) : corps narratif
  complet du 2026-10-22 au 2026-11-12, déplacé verbatim par D-068.
- Ce fichier ne conserve que le statut par composant, la synthèse des lots et
  les jalons. Fenêtre de détail : 90 jours ; au-delà, résumer et déplacer vers
  `memory-bank/archives/`.
- L'historique Python legacy est archivé dans
  `/home/kidpixel/workflow_mediapipe.zip` (D-086).
