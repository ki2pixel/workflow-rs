# Contexte actif

## Tâche en cours

**Aucune tâche active** — Réorganisation documentaire complète (Vagues 1, 2 et 3) livrée et vérifiée.

## Dernière session

- [2026-12-22 21:13:00] - **Réorganisation de `docs/` — Vague 3** :
  - Bandeau d'une ligne « bilan figé » ajouté sur les 21 fichiers `docs/lots/*.md` avec renvoi vers les fiches vivantes (`docs/pipeline/`, `docs/crates/`, `docs/architecture/API-HTTP.md`, `docs/exploitation/TESTS-ET-PARITE.md`).
  - `AGENTS.md`, `.agents/skills/workflow-docs-updater-plus/SKILL.md` et `resources/docs_sync_checklist.md` alignés sur les deux couches (vivante vs preuves figées).
  - Commentaires `//!` rustdoc enrichis sur les 8 crates (`workflow-core`, `workflow-schema`, `workflow-steps`, `workflow-tpu`, `workflow-ingest`, `workflow-server`, `workflow-bridge/src/main.rs`, `workflow-cli/src/main.rs`), sans changement de code.
  - Validation : 21 bandeaux et 8 en-têtes `//!` à 0 référence cassée, `git diff --check`, `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` et `cargo test --workspace` (730 listés : 728 passés, 0 échec, 2 ignorés) verts. `runtime/`, `config/config.toml` et `/mnt/cache` non modifiés.

- [2026-12-22 21:10:00] - **Réorganisation de `docs/` (Vagues 1 et 2)** :
  - Ajout d'une couche vivante 100 % Rust en français à côté de `docs/lots/` (figé en preuves datées, 136 refs préservées dans 35 fichiers) : `docs/guide/{demarrage,architecture,developpement,cli}.md`, `docs/pipeline/{00-vue-ensemble,01-step1-extraction..10-qa}.md` (11 fiches, dont synthèse `09-post-step8.md`), `docs/crates/{workflow-server,workflow-ingest,workflow-tpu,workflow-core-schema,workflow-bridge,frontend-web}.md`, `docs/architecture/API-HTTP.md` (16 routes Axum `:5019`), `docs/exploitation/{SECURITE,MONITORING,TESTS-ET-PARITE}.md`.
  - `docs/README.md` réorganisé en deux couches (Vivante / Preuves & historique) avec règle anti-duplication ; bandeau d'orientation ajouté en tête de `docs/architecture/CONTRAT-ENVIRONNEMENT.md` (corps historique intact).
  - Vérification : 0 lien Markdown cassé dans `docs/README.md`, 0 chemin repo-relatif cassé dans les 25 nouveaux fichiers, aucune mention legacy active, `git diff --check`, `./target/release/workflow-cli config check` et `cargo fmt --check` verts. `runtime/`, `config/config.toml`, `/mnt/cache`, `crates/` et `docs/lots/` non modifiés.

- [2026-12-22 19:10:00] - **Missions A7/A6 sur numéro de lot réutilisé (D-090)** :
  - Cause du lot 287 : deux missions en base pour le lot 287 (26/10 et 22/12), A7 renvoyait `ambiguous_lot` avant `match_video` ; `qvema.png` restait importé dans le chutier sans calque de composition.
  - `post/a7.rs` : `select_mission` départage les missions d'un lot réutilisé par le titre de la vidéo ; fenêtre temporelle du projet en filtre secondaire si plusieurs missions mentionnent le titre ; sinon `review ambiguous_lot`, jamais la plus récente.
  - `workflow-core/src/mission.rs` : `SdmTemplateIndex` indexe toutes les missions et exige un match unique `(lot, titre)` ; deux missions portant la même vidéo restent refusées.
  - Validation : nouveaux tests A7 (lot 287 reproduit, fenêtre, aucun match) et `SdmTemplateIndex` (titre unique vs doublon) ; reproduction sur copie `/tmp/opencode/repro287` avec base email copiée : `recadrage_lot_287_20261222` retenue, `qvema.png` static `0–106.44 s` (`local_docs`), 42 calques, audit `pass` ; `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (730 listés : 728 passés + 2 ignorés), build release `workflow-server`/`workflow-cli` verts. `/mnt/cache` et `runtime/` non modifiés.
  - Documentation : `LOT-12-A7-MISSIONS.md`, `LOT-9-POST-STEP8.md`, `CONTRAT-ENVIRONNEMENT.md`, `pipeline-standards.md`, D-090.

- [2026-12-22 12:43:30] - **Passage au port `5019` et correctifs de démarrage serveur (D-089)** :
  - Cause initiale : `127.0.0.1:5004` occupé par Bitwarden `Icons` (`PID 48244`, `/home/kidpixel/Bitwarden/local-runtime/bin/Icons/Icons`) ; `workflow-server` échouait avec `Address already in use (os error 98)`.
  - Port `5004` → `5019` dans `config/config.toml`, `crates/workflow-core/src/config.rs` (`ServerConfig::default`), `scripts/start-rust.sh` et `scripts/switch-rust.sh`.
  - `crates/workflow-server/src/main.rs` : `bind_listener` exécuté avant `state.ingestion.spawn_monitor()` (avec test `bind_listener_reports_occupied_port`) et ajout de `source_step1` (via `config.step1_source_dir()`) dans la sortie `--check`.
  - `scripts/switch-rust.sh` : `check` lit `source_step1` depuis la sortie de `workflow-server --check` au lieu de parser `[steps.step1]` dans le TOML brut (faux positif corrigé quand `source_dir` dérive de `paths.downloads`).
  - Validation : `bash -n`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (726 listés : 724 passés, 0 échec, 2 ignorés), `cargo build --release -p workflow-server -p workflow-cli` et `./scripts/switch-rust.sh check` verts (`port: 5019`, `source STEP1: /home/kidpixel/workflow-rs/runtime/downloads`). Serveur non démarré (webhook réel actif).

- [2026-12-22 00:42:00] - **Synchronisation documentaire (`/docs-updater`)** :
  - Audit structurel et métrique vérifié : 8 crates, 69 324 lignes Rust, `TODO|FIXME|HACK` = 0, `unwrap\(|expect\(` = 1 381 (tests/invariants inclus), `cargo clippy --workspace --all-targets -- -D warnings` vert, `cargo test --workspace -- --list` = 725 tests (723 exécutés + 2 ignorés), `config/config.toml` = 188 clés terminales (8 sections racines), `effectcraft-cli 0.27.0` installé, 0 lien Markdown cassé.
  - Écarts corrigés : `README.md` (D-087 OCR CUDA/parallélisme A1/A2, état réel `a2_ocr`, D-088 dans l'intro et `LOT-6`, `env.map.toml` gelé, `LOT-7` historique), `AGENTS.md` (`effectcraft-cli 0.27.0`, résumés D-087/D-088 et runtime GPU OCR), `docs/README.md` (date `2026-12-22`, D-086 → D-088), `docs/architecture/CONTRAT-ENVIRONNEMENT.md` (`1.13`, ajout de `[email_proxy]` §8), `docs/lots/LOT-1-STEP8.md` (`0.27.0`), `docs/lots/{LOT-2-STEP2,LOT-3-STEP4,LOT-4-STEP3,LOT-5-ORCHESTRATOR,LOT-7-INTEGRATION,LOT-8-INGESTION}.md` (retrait des mentions obsolètes « non branché » / dual-run / `sync-backends.sh`), `.agents/skills/workflow-operator/SKILL.md` (`725` tests, retrait `sync --apply`), `.agents/skills/workflow-docs-updater-plus/resources/docs_sync_checklist.md` (retrait `sync --help`), `.agents/skills/pipeline-diagnostics/SKILL.md` (`WORKFLOW_LEGACY_ROOT`, OCR CUDA D-087, `SYNC-BACKENDS` historique), `.agents/workflows/enhance_complex.md` (`8 crates`) et `.agents/rules/prompt-injection-guard.md` (retrait `sync --apply`).

- [2026-12-21] - **Profil STEP1 1920×1080 et redimensionnement 4K/720p (D-088)** :
  - `workflow-steps/src/step1/normalize.rs` : `ffprobe` lit `width,height` du premier flux vidéo (résolution absente = erreur d'analyse), `is_conformant` exige exactement 1920×1080 (constantes en dur), filtre `scale=1920:1080:flags=lanczos` ajouté après `yadif`/`fps` dans la passe unique GPU/CPU, log de redimensionnement et du succès avec résolution finale, avertissement sur artefacts aval existants.
  - Rattrapage : `step1 normalize-only` sélectionne sans `--force` les 4K et 720p déjà extraits ; `runtime/` et `/mnt/cache` non modifiés.
  - Tests : 38 tests STEP1 (parsing résolution, conformité 4K/720p/absent, ordre des filtres, arguments ffmpeg 4K et 720p, 1080p sans scale, artefacts aval, ffprobe sans dimensions) ; `cargo test --workspace` 723 passés + 2 ignorés, `fmt --check`, `clippy -D warnings`, build release `workflow-server`/`workflow-cli` verts.
  - Validation réelle sur copies `/tmp` des trois exemples 3840×2160 : 3/3 en 42,1 s murales GPU, sorties 1920×1080 progressives 25 fps H.264 yuv420p AAC, trames conservées, tailles 40,5/28,4/72,4 Mo contre 357/295/789 Mo ; second passage 3 ignorées ; MP4 720p synthétique agrandi en 1920×1080 ; témoin 1080p md5 inchangé ; contrôle STEP4 10 s : 4,83 s / 20,47 s CPU user / 1,58 Go RSS en 4K contre 2,44 s / 6,12 s / 458 Mo en 1080p.
  - Documentation : `docs/lots/LOT-6-STEP1.md`, `docs/architecture/CONTRAT-ENVIRONNEMENT.md`, `.agents/rules/pipeline-standards.md`, `.agents/skills/workflow-operator/SKILL.md`, `README.md`, D-088.

- [2026-12-21] - **Accélération post-STEP8 A1/A2 et OCR CUDA (D-087)** :
  - `post/parallel.rs` + `A1Options.workers` : `parallel_map` déterministe pour les `cropdetect` A1 et les frames OCR ; réassemblage dans l'ordre d'entrée (médiane Y inchangée).
  - `post/detect.rs` : scan A2 avec `a2_band_threads` (64 en production), statistiques et médiane temporelle parallèles via rayon, réutilisation des specs `ffprobe`.
  - `post/a2.rs` + `vision/ocr.rs` + `vision/inference.rs` : `A2OcrRuntime` persistant, extraction/préchargement parallèle des frames via sonde `ocr_gate_needed`, sessions PP-OCR CUDA (`a2_ocr_device = "cuda"`, préchargement `nvidia/*/lib`, cuDNN heuristique, TF32 off, verrou matériel) avec repli CPU (`a2_ocr_cpu_onnxruntime`).
  - `post/run.rs` + CLI : runtime OCR partagé entre dossiers (`run_post_for_folders_separate`), `overlap_stages` (scan puis A1 recouvrant l'OCR), `project_concurrency` optionnel, cache de catalogue/index hoisté.
  - `config/config.toml` : runtime GPU TransNet + repli vendor, `workers = 24`, `overlap_stages = true`, `a2_band_threads = 64`, `project_concurrency = 1`.
  - Validation : lots `237/264/266/271/273` sur copies `/tmp`, somme temps mural 91,8 → 28,2 s, parité JSON (hors chemins/timings) et `.ecproj` octet pour octet, OCR CPU/CUDA identique ; `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` et build release `workflow-server`/`workflow-cli` verts. Documentation : `docs/lots/LOT-9-POST-STEP8.md`, `docs/architecture/CONTRAT-ENVIRONNEMENT.md`, D-087.

- [2026-12-21] - **Décommissionnement officiel du legacy Python (D-086)** :
  - Archivage constaté de `/home/kidpixel/workflow_mediapipe` dans `/home/kidpixel/workflow_mediapipe.zip` (1,8 Go, 29 142 entrées, `testzip()` OK), puis suppression du dossier et du raccourci `~/Bureau/Legacy_Workflow.desktop`.
  - Découplage code/config : `config/config.toml` sans `[legacy]`, `steps.step3.onnxruntime` vers `vendor/libonnxruntime.so.1.23.2` (SHA-256 identique) ; retrait de `LegacyConfig`, `ResolvedLegacyPaths`, garde legacy d'isolation, refus port 5003 et `workflow-hw.lock`.
  - Suppression du crate `workflow-sync`, de la sous-commande `workflow-cli sync`, de `scripts/sync-backends.sh` et de la synchronisation au démarrage de `scripts/start-rust.sh` ; `scripts/switch-rust.sh` ne sonde plus `:5003`. `workflow-cli history import` est conservé (import générique en lecture seule).
  - Outillage gelé documenté (D-086) : `parity/`, `tools/parity/`, `scripts/import-models.py` (`WORKFLOW_LEGACY_ROOT`), `scripts/validate-step1.py`, `config/env.map.toml`, manifeste des modèles.
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` = 715 tests listés (713 exécutés + 2 ignorés, 0 échec), `cargo build --release -p workflow-server -p workflow-cli`, `workflow-cli config check`, `scripts/switch-rust.sh check` et chargement de `vendor/libonnxruntime.so.1.23.2`.

- [2026-12-19 22:31:00] - **Reconstruction `transnet_cv5_env` et `env` en Python 3.11 (`uv`) & validation STEP2 réelle** :
  - Cause : l'upgrade Ubuntu 22.04 → 24.04.5 LTS a basculé `/usr/bin/python3` vers `3.12.3`, cassant les deux venvs créés en `3.10.12`.
  - Sauvegarde hors `/mnt/venv_ext4/` (6,9 Go total, 1,1 Go libres initialement) dans `/home/kidpixel/.cache/venv-backups/20261219/`, export exact des freezes depuis `*.dist-info/METADATA`, reconstruction propre via `uv 0.10.2` sur `cpython-3.11.14-linux-x86_64-gnu` (indépendant des futurs upgrades Ubuntu), puis suppression des dossiers de backup (freezes/métadonnées 32 Ko conservés ; `/` : 23 Go libres, `/mnt/venv_ext4` : 1,2 Go libres).
  - `/mnt/venv_ext4/transnet_cv5_env` (4,4 Go) : 29/29 paquets applicatifs exacts (`onnxruntime-gpu==1.23.2`, `nvidia-cudnn-cu12==9.23.1.3`, `numpy==2.2.6`, `opencv-python==4.13.0.92`, `opencv-python-headless==4.13.0.92`, `scenedetect==0.7`), `pip check` OK, inférence CUDA `transnetv2.onnx` (`EXHAUSTIVE`, `use_tf32=0`, `[8, 100, 27, 48, 3]` → `[8, 100, 1]`, `load=0.35s`, `infer=0.68s`) OK.
  - `/mnt/venv_ext4/env` (370 Mo) : 182/182 paquets applicatifs exacts (dont les 15 absents de `requirements_env.txt` et `ijson==3.5.0` backend `yajl2_c`) + `pbr==7.1.3` (`bandit 1.7.5` OK) + `setuptools==81.0.0` (`<82`, `pkg_resources` OK avec warning de dépréciation) ; `pip check` OK.
  - Alignement `python3.10` → `python3.11` dans `config/config.toml`, `scripts/pilot-b2-logo-detector.py`, `tools/parity/parity.py` (fallback `python3.10` conservé), `crates/workflow-steps/examples/yolo_bench.rs`, `.agents/skills/{onnx-runtime-cuda-expert/SKILL.md,pipeline-diagnostics/SKILL.md,pipeline-diagnostics/resources/env_health_checklist.md}` et `docs/lots/LOT-2-STEP2.md`. Dépôt legacy `/home/kidpixel/workflow_mediapipe` non modifié (`tests/integration/test_step2_cv5_integration.py:35` reste en `python3.10`).
  - Validations : `workflow-cli config check`, `py_compile`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (742 passés / 0 échec / 2 ignorés), test STEP2 CUDA synthétique en `/tmp`, et STEP2 réelle sur `runtime/projets_extraits/237 Camille/docs/Le rêve prémonitoire de Marguerite sur son casting à la Star Ac !.mp4` (21 scènes, 2 484 trames, 3,59 s, CSV `\r\n` strict).

- [2026-11-28 22:42:00] - **Synchronisation documentaire (`/docs-updater`)** :
  - Audit structurel et métrique complet (9 crates, 71 338 lignes Rust, `cargo clippy` et `cargo fmt` verts, `cargo test --workspace` = 744 tests listés / 742 passés / 2 ignorés, 184 clés terminales dans `config/config.toml`, `effectcraft-cli 0.25.1`).
  - Alignement de `README.md`, `AGENTS.md`, `docs/README.md`, `docs/architecture/CONTRAT-ENVIRONNEMENT.md` (`1.11`), `parity/DRIFT.md`, `docs/lots/{LOT-1-STEP8,LOT-4-STEP3,LOT-5-ORCHESTRATOR,LOT-9-POST-STEP8,LOT-12-A7-MISSIONS}.md`, `docs/etudes/SPEC-RUST-CORPUS4-POST-STEP8.md`, `docs/exploitation/{SWITCH-PUBLIC,SYNC-BACKENDS}.md`, des règles/skills `.agents/` et de la `memory-bank/` sur `D-070` → `D-085` (Vuexy `D-085`, focus overlay `D-084`, STEP3 `YAMNET_PROGRESS`/`ECAPA_PROGRESS`, Corpus 4 `D-082`/`D-083`, fuzzy/cascade `b6ec066`, `effectcraft-cli` et noms `.desktop` réels).

- [2026-11-28 22:21:30] **Correctifs logs & progression STEP3** :
  - `assets/web/static/utils/logPatterns.js` : exclusion des compteurs à zéro (`(?<!\b0+\s+)`) dans `LOG_ERROR_PATTERN` pour que `0 échec(s)` n'apparaisse plus en rouge, et ajout de `succès` à `LOG_SUCCESS_PATTERN`.
  - `crates/workflow-steps/src/step3/mod.rs` & `crates/workflow-server/src/progress.rs` : émission de `YAMNET_PROGRESS` toutes les 50 fenêtres + prise en compte monotone de `YAMNET_PROGRESS` (`0→10 %`), `ECAPA_PROGRESS` (`10→95 %`), `INTERNAL_PROGRESS` (`95→100 %`, ou `10→100 %` sans parole) et `SKIP_NO_AUDIO`.
  - `assets/web/static/uiUpdater.js` : prise en charge explicite de `progress_current_fractional == 0` et calcul `(k/N)` multi-vidéos exact via `Math.floor(fractional) + 1`.
  - Binaire `target/release/workflow-server` et `target/release/workflow-cli` recompilés (recharger la page Web et redémarrer le serveur `:5004` s'il tournait déjà pour charger le nouveau binaire).

- [2026-11-28 22:00:30] **Refonte visuelle frontend Vuexy v10.11.1 (D-085)** :
  - Socle offline compatible CSP stricte dans `assets/web/static/vendor/` (`vuexy-core.css`, `bootstrap.bundle.min.js` sans `eval`, `tabler-subset.css` à 44 icônes Tabler SVG).
  - Template `assets/web/templates/index_new.html` refondu en dashboard 2 colonnes sans sidebar (`col-xl-8` timeline + `col-xl-4` panneau sticky Moniteur Système / Webhook / Téléchargements), thème sombre par défaut (`Vuexy Dark` / `Vuexy Light`), exposition du nom GPU, du disque (`/api/system_monitor`) et du statut webhook (`/api/csv_monitor_status`).
  - Feuilles CSS consolidées dans `assets/web/static/css/{variables,themes,base,vuexy-workflow}.css` et anciennes feuilles modulaires supprimées ; modules ES mis à jour (`popupManager.js`, `themeManager.js`, `utils.js`, `scrollManager.js`, `downloadsListManager.js`, `uiUpdater.js`, `apiService.js`, `eventHandlers.js`, `csvWorkflowPrompt.js`, `main.js`) avec correctifs des accesseurs `dom.get*()`, sans casser `D-084`.
  - Tests serveur (`crates/workflow-server/src/http.rs`) et documentation/skills frontend (`assets/web/README.md`, `frontend-timeline-designer`, `logs-overlay-conductor`) mis à jour.
  - Note : l'ouverture de l'overlay de logs pendant une vraie exécution STEP hardware (`D-084`) reste à observer si besoin en exploitation réelle (l'ouverture/fermeture Escape/restauration de focus a été validée dans Playwright).

- [2026-11-26] **Correctif du gel de l'overlay de logs (D-084)** :
  - `popupManager.js` : le déclencheur de popup est mémorisé dans une variable
    de module, plus dans `AppState` ; la restauration du focus et le focus trap
    sont inchangés ;
  - `state/AppState.js` et `state.js` : retrait du champ
    `focusedElementBeforePopup` et des helpers associés ;
  - `main.js` : `findStateChanges()` ne parcourt que les objets simples, avec
    `Object.keys()` et une garde de paires visitées ; tableaux et objets hôtes
    sont des feuilles ;
  - validation : `node --check` sur les quatre modules, harnais Node temporaire
    (diff imbriqué, cycles simples, objet hôte cyclique, profondeur, 20 ticks de
    polling avec overlay ouvert, restauration du focus), tests de rendu
    Minijinja ;
  - documentation : `assets/web/README.md`, `systemPatterns.md`, D-084.

- [2026-11-22] **Activation production des garde-fous (D-083)** :
  - `config/config.toml` : `a7_global_fallback = true`,
    `a1_native_ambiguous_guard = true`, `a1_66m_prior = true`,
    `a2_review_triage = true`, priors `"Un Jour Un Doc"` et
    `"Les Marseillais"` déclarés en fin de table `[steps.step8.post]` ;
  - backfill `email sync --limit 200` : 104 missions en base, lots 2–367,
    lot 115 présent ;
  - canaries A7 : 278 `noop` lot 209, 327 `les marseillais.png` lot 277,
    379 `elodie poux.png` lot 185, 116 `lmf.png` lot 115 ;
  - canaries A1 : 363 0 apply / 34 revues de garde, 361 58 applies / 0 revue,
    101 3/3 rétrogradés `66 Minutes` ;
  - canaries A2 : 31 deux applies `review_banner_apply` (206,6 % et 200,8 %),
    280 revues `review_only` non noopées, 279 apply 210 % préservé ;
  - build release serveur + CLI et `switch-rust.sh check` verts.

- [2026-11-22] **Correctifs A7/A2 et reprise du déploiement (D-082)** :
  - `workflow-steps/post/a7.rs` : suppression des préfixes de régie (`M6 - `,
    `W9 - `, `TEVA - `, `Gulli - `, `6ter - `, `PP - `, `Paris Première - `)
    et matching flou Dice ≥ 0,75 / Jaccard ≥ 0,60 avec au moins 5 tokens ;
  - `workflow-steps/post/a2.rs` : `apply_emission_prior` avant
    `triage_reviews`, marquage `review_only` sur les revues et garde-fou du
    triage ;
  - `workflow-steps/post/run.rs` : résolution d'émission source → stem →
    mission → PNG `docs/` unique (fail-closed) ;
  - validation : 221 tests `post::`, 739 tests workspace listés (737 exécutés
    + 2 ignorés), fmt, clippy `-D warnings` et build release verts ;
  - canaries : A7 278/327/379/116 verts, A2 31 UJUD `review_banner_apply`,
    A2 280 Les Marseillais `review_only`, 279 *C'est la famille* préservé ;
  - documentation : `docs/etudes/SHADOW-RUN-CORPUS4.md` (Phase 0 34/34 et
    58/58) et `docs/etudes/SPEC-RUST-CORPUS4-POST-STEP8.md`.

- [2026-11-22] **Garde-fous Corpus 4 post-STEP8 (D-082)** :
  - `workflow-core/config.rs` : flags typés `a1_native_ambiguous_guard`,
    `a1_66m_prior`, `a2_review_triage`, `a2_emission_priors` et
    `a7_global_fallback`, tous désactivés par défaut ;
  - `workflow-steps/post/a7.rs` : fallback global borné, `received_at`
    prioritaire, rejet des dates absentes/invalides, `match_source` additif ;
  - `workflow-steps/post/run.rs` : fallback désactivé si le `mtime` du projet
    est indisponible et `match_source` écrit uniquement si le drapeau est actif ;
  - `workflow-steps/post/a1.rs` : natif mémoïsé (pas de double ffmpeg) et
    garde-fou utilisé comme veto, sans réécriture de géométrie ;
  - `workflow-steps/post/a2.rs` : triage avec revérification OCR structurée et
    `review_only` prioritaire sur `review_banner_apply` ;
  - validation : 214 tests `post::`, 732 tests workspace listés (730 exécutés
    + 2 ignorés), fmt, clippy `-D warnings` et build release verts.

- [2026-11-19] **Correctif STEP8 `URIError` et erreur CLI (D-081)** :
  - `assets/effectcraft/MediaSolution.jsx` : `safeDecodeURI` avec `try/catch`,
    `findMatchingCsv` compare le nom décodé puis le nom brut,
    `decodeNameForLog` réutilise `safeDecodeURI` ; copie installée synchronisée ;
  - `workflow-steps/src/step8.rs` : objet d'erreur de premier niveau distingué
    entre `prefs.set`/`(step 0)` (bloquant, message conservé) et
    `file.runScript`/`(step 1)` (journalisé, `CliOutcome` en échec) ; le driver
    écrit `MS_BATCH_RESULT` via `$.writeln` (tee progression) ;
  - tests : `cli_script_error_writes_failure_report_with_batch_details`,
    `cli_prefs_error_still_mentions_scripting_preference` ; suite workspace
    706 listés (704 exécutés + 2 ignorés), fmt, clippy et build release verts ;
  - validation réelle `effectcraft-cli 0.24.1` sur `/mnt/cache/122 Camille` :
    5 CSV appariés (dont `92%`), 5 bruts + 5 assists,
    `step8_run_20261119_213656.json` avec `success: true` et
    `cli_return_code: 0` ;
  - documentation : D-081, `docs/lots/LOT-1-STEP8.md`.

- [2026-11-16] **Template SDM par mission (D-080)** :
  - `workflow-core/src/mission.rs` : `SdmTemplateIndex`, `SdmTemplateMatch`,
    `sdm_template_instruction` ; règle stricte `sdm.png` exclusif, lot unique,
    rejet des lots ambigus ;
  - `workflow-steps/src/template.rs` : `Bypass` accepte les missions et le
    drapeau `mission_template` ; `probe` garde le profil 1920×1080 25 fps ;
  - `workflow-steps/src/post/a6.rs` : déclencheur mission après échec des
    préfixes, champs `trigger` / `mission` additifs ;
  - `workflow-steps/src/post/{run,direct}.rs` : index construit depuis les
    missions CLI, A7 dédupliqué comme avant ;
  - `workflow-cli/src/main.rs` : cache local STEP3–STEP7, synchronisation
    unique STEP2, `template_bypass` partagé ;
  - configuration : `mission_template = true` dans `config/config.toml` ;
  - tests : index mission, ambiguïté, logos multiples, profil 30 fps, A6
    mission, drapeau désactivé, génération directe ;
  - documentation : D-080, `LOT-9-POST-STEP8.md`,
    `CONTRAT-ENVIRONNEMENT.md`, `pipeline-standards.md`, `progress.md`.

- [2026-11-16] **Audit frontend Rust — Correctif 6 (D-079)** :
  - `assets/web/templates/index_new.html` : `#logs-column-global` reçoit
    `role="dialog"`, `aria-modal="true"` et
    `aria-labelledby="log-panel-title"` ; `#log-panel-title` est inchangé ;
    `popupManager.js` et `uiUpdater.js` ne sont pas modifiés ;
  - `assets/web/static/css/layout.css` : suppression du bloc
    `.local-downloads-section` (`opacity: 0`, `.downloads-visible`,
    `prefers-reduced-motion`) et du grid compact `.steps-column` avec son media
    query 1200 px ;
  - `assets/web/static/css/components/controls.css` : suppression des règles
    `#run-all-steps-button` et `#run-all-steps-button:hover` ;
  - `assets/web/static/css/components/steps.css` : `transition: opacity` du mode
    compact conservée ; `components/workflow-buttons.css` :
    `min-height: var(--touch-target-min)` conservée dans la règle de base ;
  - validation : reconstruction exacte de l'arbre pré-changement depuis `HEAD`,
    `tinycss2` 0 erreur sur les cinq feuilles, A/B Firefox 158 headless
    1400 px et 700 px (styles calculés et tailles identiques, seuls quatre
    longhands grid inertes diffèrent sous `display: flex`), `grep` ciblés,
    assertions ARIA dans le test de rendu Minijinja,
    `cargo test -p workflow-server --lib` (46 tests), les deux tests de rendu,
    `cargo test --workspace` (689 listés, 687 exécutés + 2 ignorés),
    `cargo fmt --check`, clippy `-D warnings` et `git diff --check` verts ;
    aucun fichier de production ni dépôt Python legacy modifié ;
  - documentation : grille et synthèse dans
    `docs/validation/audits/2026-11-16-audit-frontend-rust.md`,
    `docs/README.md`, `systemPatterns.md` §14, `progress.md`, D-079.

- [2026-11-16] **Audit frontend Rust — Correctif 5 (D-078)** :
  - `assets/web/static/utils/WorkerManager.js` : réponse périmée sur un canal
    → `resolve(null)` + `console.debug` (chemin Worker et fallback synchrone) ;
    `destroy()` attaché à `beforeunload` derrière un garde `typeof` ;
  - `assets/web/static/uiUpdater.js` : `updateSpecificLogUI` et
    `updateMainLogOutputUI` ignorent `null` avant la mutation DOM ;
  - sept modules (`main.js`, `apiService.js`, `sequenceManager.js`,
    `timerManager.js`, `uiUpdater.js`, `utils/PerformanceMonitor.js`,
    `utils/PerformanceOptimizer.js`) importent `PollingManager.js` sans
    `?v=20261025a` ;
  - `assets/web/static/csvWorkflowPrompt.js` : huit badges canoniques
    (Extraction → Media Solution) et texte « étapes 1-8 » ;
  - validation : `node --check` sur les neuf modules, harnais Node jetables
    6/6 (fallback) et 5/5 (Worker simulé, `unhandledrejection` vide), `grep`
    résiduel vide, `cargo test -p workflow-server --lib` (46 tests), les deux
    tests de rendu Minijinja, `cargo test --workspace` (689 listés, 687
    exécutés + 2 ignorés), `cargo fmt --check`, clippy `-D warnings` et
    `git diff --check` verts ; aucun fichier de production ni dépôt Python
    legacy modifié ;
  - documentation : grille et plan dans
    `docs/validation/audits/2026-11-16-audit-frontend-rust.md`,
    `systemPatterns.md` §14, `progress.md`, D-078.

- [2026-11-16] **Audit frontend Rust — Correctif 4 (D-077)** :
  - `assets/web/static/css/components/steps.css` : quatre `box-shadow` passent
    à `rgb(var(--accent-primary-rgb) / 0.2)`, `0.26`, `0.26` et
    `rgb(var(--status-running-rgb) / 0.25)` (survol, `:focus-within`,
    `.is-selected`, statuts `running`/`starting`/`initiated`) ;
  - `assets/web/static/css/components/csv-workflow-prompt.css` :
    `.workflow-launch-btn` et son survol passent à
    `rgb(var(--accent-primary-rgb) / 0.3)` et `/ 0.4` ;
  - aucun changement de `variables.css`, des sélecteurs contractuels, des
    valeurs d'alpha, du HTML/JS ou des contrats HTTP/JSON/CSV ; aucun
    préprocesseur ni dépendance Node/npm ;
  - validation : `grep -rn -- "rgba(var(--" assets/web/static/css/` vide,
    `tinycss2` sans erreur (105 + 36 règles, 362 + 186 déclarations),
    accolades/parenthèses équilibrées, A/B Chromium confirmant les six ombres
    calculées (l'ancienne forme via variable calcule `none`), `cargo test
    -p workflow-server --lib` (46 tests), les deux tests de rendu Minijinja,
    `cargo test --workspace` (689 listés, 687 exécutés + 2 ignorés),
    `cargo fmt --check` et clippy `-D warnings` verts ; aucun fichier de
    production ni dépôt Python legacy modifié ;
  - documentation : grille et plan dans
    `docs/validation/audits/2026-11-16-audit-frontend-rust.md`,
    `systemPatterns.md` §14, `progress.md`, D-077.

- [2026-11-16] **Audit frontend Rust — Correctif 3 (D-076)** :
  - `assets/web/static/state/AppState.js` : `subscribeToProperty` notifie via
    `!this._areValuesEqual(newValue, oldValue)` ;
  - `getStateProperty` retourne `this._deepClone(value)` ; `_deepClone` conserve
    la référence des objets hôtes (nœud DOM de `focusedElementBeforePopup`) et
    `_mergeDeep` les traite comme des feuilles en clonant les tableaux ;
  - `reset()` remplace l'état complet et restaure les 11 clés `ui`, avec
    `theme: 'dark-pro'` au constructeur comme après reset ; purge
    `localStorage` conservée ;
  - validation : `node --check`, harnais Node jetable 15/15 (isolation
    `csvDownloads`, clones isolés, reset exhaustif et idempotent, référence DOM
    et horodatages `Date` conservés), `cargo test -p workflow-server --lib`
    (46 tests), les deux tests de rendu Minijinja, `cargo test --workspace`
    (689 listés, 687 exécutés + 2 ignorés), `cargo fmt --check` et clippy
    `-D warnings` verts ; aucun fichier de production ni dépôt Python legacy
    modifié ;
  - documentation : grille et plan dans
    `docs/validation/audits/2026-11-16-audit-frontend-rust.md`,
    `systemPatterns.md` §14, `progress.md`, D-076.

- [2026-11-16] **Audit frontend Rust — Correctif 2 (D-075)** :
  - `assets/web/static/utils/PerformanceMonitor.js` :
    `errorHandler.getStats()` → `getErrorStats()` dans
    `generatePerformanceReport()` ; `{ pauseWhenHidden: true }` sur
    `perf-memory-usage` et `perf-periodic-reporting` ; `sendPerformanceReport()`
    envoie via `this.originalFetch || globalThis.fetch` avec `X-Worker-Token`
    issu de `<meta name="worker-token">` ;
  - `assets/web/static/utils/PerformanceOptimizer.js` :
    `{ pauseWhenHidden: true }` sur le poller de développement
    `perf-optimizer-stats` ;
  - validation : `node --check` sur les deux modules, harnais Node jetable
    (rapport sans exception, `components.errorHandler` conforme, trois pollers
    dans `pauseOnHide`, télémétrie absente de `metrics.apiCalls`, token
    transporté, instrumentation applicative intacte), `cargo test
    -p workflow-server --lib` (46 tests), les deux tests de rendu Minijinja,
    `cargo test --workspace` (689 listés, 687 exécutés + 2 ignorés),
    `cargo fmt --check` et clippy `-D warnings` verts ; aucun fichier de
    production ni dépôt Python legacy modifié ;
  - documentation : grille et plan de remédiation dans
    `docs/validation/audits/2026-11-16-audit-frontend-rust.md`,
    `systemPatterns.md` §14, `progress.md`.

- [2026-11-16] **Audit frontend Rust — Correctif 1 (D-074)** :
  - `assets/web/static/utils/DOMBatcher.js` : `escapeHtml` remplace le couple
    `createElement('div')`/`innerHTML` par cinq `replace` successifs (`&`, `<`,
    `>`, `"`, `'`), avec `null`/`undefined` → `''` et `String(text)` ;
  - `assets/web/static/apiService.js` : import nommé de `DOMUpdateUtils` et
    `safeMsg` dans `handleStepFailure` avant `updateMainLogOutputUI` ;
  - validation : `node --check` sur les deux modules et cas d'échappement
    (balises, guillemets, apostrophes, `null`, nombres), `cargo test
    -p workflow-server --lib` (46 tests), les deux tests de rendu Minijinja,
    `cargo test --workspace`, `cargo fmt --check` et clippy `-D warnings`
    verts ; aucun fichier de production ni dépôt Python legacy modifié ;
  - documentation : grille de suivi dans
    `docs/validation/audits/2026-11-16-audit-frontend-rust.md`,
    `systemPatterns.md` §14.

- [2026-11-16] **Modularisation règles Antigravity & ignore (D-073)** :
  - Création de `.antigravityignore` pour filtrer les répertoires volumineux du contexte ;
  - Densification générale de l'ensemble des règles (`pipeline-standards.md` à 4,0 Ko, `v5.md` à 2,9 Ko, `prompt-injection-guard.md` à 3,2 Ko, `codingstandards.md` à 4,8 Ko) ;
  - 100 % des règles du dépôt sont désormais strictement sous 5,4 Ko, éliminant les alertes IDE de limite de tokens ;
  - Alignement des workflows `/enhance` et `/enhance_complex` pour référencer systématiquement `pipeline-standards.md` et `test-strategy.md` en plus de `codingstandards.md`.
- [2026-11-16] **Alignement du standard de codage (D-072)** :
  - §2 : `workflow-steps` expose `template`, `post/`, `qa/`, `vision/` ;
    `workflow-cli` documente `step1`…`step8`, `post`, `qa`, `retention`, `sync`,
    `webhook`, `email`, `download`, `history`, `config` ;
  - §3 : répartition `thiserror`/`anyhow` vérifiée dans le code (`TpuError` en
    `Display` manuel), exceptions de sortie `POST_*`/JSON, champs additifs ;
  - §4/§8 : dérivation `paths.base` (D-071), purge `.part`/`.tmp`/`.*.tmp.*`/
    `_temp_*`, `allow_remote` avec `secret_key` robuste, interdits post/QA ;
  - §5 : template direct SDM/LPHDF, post A1–A7 (`_assist.ecproj`, sidecar
    `schema: 2`, `tail_overlay`, banque D-066), QA `1.5.0`/cache 12 (D-067) ;
  - `fmt`, clippy et 689 tests listés (687 + 2 ignorés) verts ; seuls des
    commentaires de module alignés, aucun artefact de production modifié.

- [2026-11-16] **Audit backend Rust — actions P2/P3 (D-071)** :
  - `mission.rs` : `strip_chars`/`char_indices()` pour les préfixes accentués
    (`Chaîne`, `Émission`, `Animé`), tests minuscules/majuscules ; `HashSet`
    dans `split_logo_tokens` et `extract_delivery_links` ;
  - `config/config.toml` : `projects`, `archives`, `logs`, `downloads`,
    `history_db` et `steps.step1.source_dir` dérivés de `paths.base` ;
    `Config::step1_source_dir()` consommé par STEP1, le serveur et le moniteur ;
  - `fsutil.rs` : purge limitée à `.part`, `.tmp` et `.*.tmp.*` ;
    `lock.rs` : PID écrit et synchronisé après `flock` ;
  - `workflow-cli` : suffixe `_tracking.json` insensible à la casse,
    `block_on_cli` current-thread, `audit_missions` en `HashSet` ;
  - `validate_server` : `allow_remote = true` exige une `secret_key` non vide
    et non préfixée `dev-` ; contrat d'environnement 1.10 ;
  - 11 tests ajoutés ; suite workspace 689 listés (687 + 2 ignorés) ;
  - `fmt`, clippy et `cargo test --workspace` verts ;
    `scripts/validate-step1.py` passe ; aucun fichier de production modifié.

- [2026-11-16] **Audit backend Rust — actions P1 (D-070)** :
  - `download.rs` : `validate_url_host` sur l'URL initiale, `probe` et
    `redirect_policy` personnalisée (3 sauts) ; refus typé `ErrorKind::Auth` ;
  - `history.rs`/`email.rs` : `parking_lot::Mutex`, suppression des
    `.expect("... verrouillé")`, `spawn_blocking` pour `needs_detail`/`upsert` ;
  - `download.rs` : `file.sync_all()` après `flush`, `sync_parent` après
    `rename` ;
  - 3 tests ajoutés (refus direct, refus de redirection, finalisation
    durable) ; 55 tests `workflow-ingest`, 678 listés au workspace ;
  - `fmt`, clippy et `cargo test --workspace` verts ; aucun fichier de
    production modifié.

- [2026-11-16] **Synchronisation documentaire post-D-069** :
  - contrat `1.8` → `1.9`, date `2026-11-13` ; contenu D-069 déjà présent ;
  - `docs/README.md` daté `2026-11-13`, renvoi D-068 clarifié ;
  - `activeContext` et `progress.md` alignés sur 675 tests ; `fmt`, clippy et
    `cargo test --workspace -- --list` vérifiés ;
  - aucun fichier de production modifié.
- [2026-11-13] **Repli A7 sur asset local corrompu (D-069)** :
  - `LogoResolver::resolve_fallback_target` (workflow-core) et reprise de
    `resolve_assets` (a7) après `asset_unreadable` / `asset_dimensions` ;
  - warning `local_asset_corrupted_fallback_used` dans `warnings` du sidecar,
    sans changer `reasons`, `missing`, ni `source: central_fallback` ;
  - échantillon réel de `183 Camille_brut.zip` sous `/tmp/opencode` (15 octets,
    SHA-256 `52ce014e…b063a4`) ; banque `LFAUIT.png` vérifiée 35 582 octets,
    SHA-256 `cc9a036f…d4e10a` ;
  - 5 tests ajoutés (1 mission, 4 A7), suite 675 listés (673 + 2 ignorés),
    `fmt` et clippy verts ;
  - aucun code JSX, `.ecproj`, `runtime/`, `config/config.toml` ni `/mnt/cache`
    modifié.
- [2026-11-12] **Benchmark, masque QA MOV et canari (D-067)** :
  - corpus 932 emails, 319 lots ; historique 785 emails (90,9 % hors absences),
    récent 147 emails (100 %) ; `format_cohorts` dans `email audit --json` ;
  - masque QA des `.mov` alpha (12–24 frames, `kind: "mov"`, MOV instable
    ignoré), `QA_SCHEMA_VERSION = 1.5.0`, `CACHE_VERSION = 12` ;
  - canari 20 missions réelles sous `/tmp/opencode` : 20/20 `apply`, 28 assets,
    0 doublon, 0 `_assist` écrit ;
  - correctif `stem_key` (espace avant `.mp4`).
- [2026-11-12] **Archivage de la memory-bank (D-068)** :
  - `memory-bank/archives/` créé ; `sessions-2026-10-to-11.md`,
    `decisionLog-archive-2026-10.md` et `progress-archive-2026-10.md`
    contiennent l'historique déplacé verbatim, avec provenance, plage de
    lignes et SHA-256 de la source ;
  - `activeContext.md` 1 166 → 134 lignes, `decisionLog.md` 2 234 → 1374,
    `progress.md` 649 → 76 ; aucune ligne source supprimée sans être
    présente à l'identique dans une archive (contrôle automatique) ;
  - index ajouté en tête du journal des décisions ; D-059 signalé comme
    numéro réservé (option C A1, non ouverte) ;
  - aucun code, `.ecproj`, `runtime/`, `config/config.toml` ni `/mnt/cache`
    modifié ; aucun commit.
- [2026-11-12] **Synchronisation documentaire post-D-067** : README, AGENTS,
  contrat 1.8, skills et aide CLI alignés sur A5/A6/A7 et 670 tests ; aucun
  changement de comportement. Détail dans l'archive des sessions.

## État du système

- Backend de production : Rust `:5019` headless via
  `scripts/switch-rust.sh` ; legacy Python archivé dans
  `/home/kidpixel/workflow_mediapipe.zip` (D-086).
- Interface : `assets/web` (Vuexy) servie par le serveur ; aucun client desktop
  natif (D-028, D-085).
- Webhook Rust activé dans la configuration depuis le 2026-10-23
  (`enabled = true`) ; il ne tourne que si le serveur est démarré.
- 730 tests unitaires listés (728 exécutés + 2 ignorés) ; pas de CI.
- Audit backend du 2026-10-24 remédié : 33 corrigés, 3 documentés
  (C3 → D-025, C4 → D-015, C8 → D-024).
- Audit backend du 2026-11-16 : actions P1 (AUD-01, AUD-02, AUD-03) remédiées
  et testées (D-070) ; constats P2/P3 (AUD-04 → AUD-10) remédiés et testés
  (D-071).
- Audit frontend du 2026-11-16 : les six correctifs sont remédiés et validés,
  soit les douze constats AUD-FE-01 → AUD-FE-12 clos — 1 (AUD-FE-01, AUD-FE-06,
  D-074), 2 (AUD-FE-02, AUD-FE-05, D-075), 3 (AUD-FE-03, AUD-FE-04, AUD-FE-11,
  D-076), 4 (AUD-FE-08, D-077), 5 (AUD-FE-07, AUD-FE-09, AUD-FE-11, D-078) et
  6 (AUD-FE-10, AUD-FE-12, D-079).
- Dernière validation : STEP1 → STEP8 sur `1720 Camille`, shadow `162/162`.
- Verrou matériel : `/tmp/workflow-rs-hw.lock`.
- Runtime : `runtime/` ; sortie finalisée : `/mnt/cache`.

## Blocages / points ouverts

1. **D-024** : le STEP4 Python régénéré sur `153 Camille` diffère de l'archive
   (4 977 objets contre 11 853). Ne pas utiliser `--prefer-raw` sur ce projet.
2. **Reverse proxy** : aucun nginx/caddy/cloudflared installé ; la bascule
   publique reste à faire.
3. **Surveillance production** : vérifier le moniteur webhook et les
   téléchargements après quelques jours.
4. **Parité STEP4** : la configuration d'origine de `153` reste à retrouver.
5. **Signaux** : les étapes 1 à 4 installent un gestionnaire `SIGTERM`/`SIGINT`
   qui termine leurs enfants ; STEP8 conserve son propre gestionnaire. Voir
   D-027.

## Prochaines actions

1. **D-024** : diagnostiquer l'écart STEP4 Python sur `153 Camille` (4 977
   objets contre 11 853) sans modifier les données de production ; ne pas
   utiliser `--prefer-raw` sur ce projet.
2. **Bascule publique** : installer le reverse proxy (aucun nginx/caddy/
   cloudflared) après lecture de `docs/exploitation/SWITCH-PUBLIC.md`.
3. **Surveillance production** : suivre le moniteur webhook, les
   téléchargements et `history stats` après quelques jours d'activité.
4. **A5/A6** : exposer `review.json` en lecture seule dans l'UI, recalibrer
   A3/A4 et traiter les 179/287 références manquantes
   (`docs/lots/LOT-9-POST-STEP8.md`).
5. **QA logos** : faire signer les 12 labels dev (`review_status = done`) et
   valider DINOv2 sur des logos inconnus et des masques partiels avant toute
   activation par défaut.
6. **D-056** : décider de l'activation de R2 (`a1_defer_on_a3`) et R6
   (`a3_relaxed_gap`) ou les laisser opt-in.
7. **Documentation** : maintenir `README.md`, `docs/README.md`,
   `docs/lots/LOT-*.md`, `CONTRAT-ENVIRONNEMENT.md`, `parity/DRIFT.md` et la
   memory-bank ; les archives restent en lecture seule.

## Rappels

- Ne pas modifier l'archive legacy `/home/kidpixel/workflow_mediapipe.zip` (D-086).
- Ne pas écrire dans `/mnt/cache` depuis un test.
- Ne pas lancer deux étapes matérielles en parallèle (verrou `/tmp/workflow-rs-hw.lock`).
- Ne pas nettoyer les quirks D-001, D-002, D-004, D-016.
- Ne pas réintroduire de client desktop Tauri/GTK/WebKit/zbus (D-028).
- Ne pas réintroduire de synchronisation inter-backends ni de second moniteur (D-086).
- Le serveur headless est lancé par `scripts/switch-rust.sh` ; ne pas
  réinstaller `workflow-server.service` sans nouvelle décision.
- Lire `.agents/rules/codingstandards.md` avant toute modification de code.

## Archives et traçabilité

- [Archives des sessions 2026-10 à 2026-11](file:///home/kidpixel/workflow-rs/memory-bank/archives/sessions-2026-10-to-11.md)
  (`memory-bank/archives/sessions-2026-10-to-11.md`) : lots B2 → 12.2, étude
  corpus 248, Grounding DINO, registre des logos et sessions du 2026-10-24 au
  2026-11-12.
- [Archives des décisions historiques (octobre 2026)](file:///home/kidpixel/workflow-rs/memory-bank/archives/decisionLog-archive-2026-10.md)
  (`memory-bank/archives/decisionLog-archive-2026-10.md`) : D-028 → D-040,
  brouillons D-058, bootstrap, migration et audits d'octobre.
- [Archives de progression (octobre 2026)](file:///home/kidpixel/workflow-rs/memory-bank/archives/progress-archive-2026-10.md)
  (`memory-bank/archives/progress-archive-2026-10.md`) : spikes STEP9,
  prototypes A5/A6, rollback Tauri, chronologie de migration et validations.
- L'index des lots et de leurs décisions vit dans `memory-bank/progress.md`
  § Synthèse des Lots ; les fiches détaillées dans `docs/lots/LOT-*.md`.
- Les archives sont en lecture seule : une nouvelle décision se consigne dans
  le fichier actif avec un renvoi vers l'archive.

## Références

- `AGENTS.md`
- `README.md`
- `docs/README.md`
- `docs/architecture/CONTRAT-ENVIRONNEMENT.md`
- `docs/lots/LOT-*.md`
- `docs/etudes/ETUDE-STEP9-AGENTIQUE.md`
- `docs/etudes/SPIKE-STEP9-PROTOCOLE.md`
- `parity/DRIFT.md`
- `memory-bank/progress.md`
- `memory-bank/decisionLog.md`
