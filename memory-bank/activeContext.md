# Contexte actif

## Tâche en cours
**Remédiation de l'audit backend** — P0 livrés (lots A–D), lots P1 livrés (`AUD-BE-02`, `03`, `05`, `06`, `07`, `14`, `17`, `18`, `21`, `25`, `28`, `30`, `32` volet CSV, `34`, `38`, `39`, `42`, `43`, `44`, `45`, `46`, `51`), Lots P2-1 (`AUD-BE-08`, `09`, `22`, `35`, `36`), P2-2 (`AUD-BE-26`, `27`, `29`, `40`, `48`, `49`, `52`), P2-3 (`AUD-BE-11`, `15`, `16`, `19`), Lot 1 (`AUD-BE-10`, `12`, `20`), Lot 2 5a (`AUD-BE-31`, `33` et volet `mouthOpen` de `AUD-BE-32`) et Lot 2 5b (`AUD-BE-47`, `53`) livrés. Les lots de remédiation de l'audit backend sont complétés.

## Dernière session

- [2026-12-30 12:34:30] - **Isolation stdin des sous-processus `process_group(0)` (`SIGTTIN`)** :
  - `post/overlay.rs` (`sample_mov_bounds`), `post/detect.rs` (`band_candidates_with_options`, `native_letterbox`) et `step1/normalize.rs` (`normalize_video`) : ajout de `-nostdin` et `.stdin(Stdio::null())` pour empêcher `ffmpeg` de se bloquer en `SIGTTIN` (`TL`) quand les tests ou le CLI tournent sous un PTY.
  - `step3/mod.rs` et `step8.rs` : ajout de `.stdin(Stdio::null())` par cohérence avec `step2`, `step4`, `step1/archive` et `workflow-server/runner` (tous les `process_group(0)` non-test isolent désormais stdin).
  - Tests : `sample_mov_bounds_passes_nostdin_and_detaches_stdin`, `ffmpeg_scans_pass_nostdin_and_detach_stdin` et assertions `[ ! -t 0 ]` / `-nostdin` / EOF dans `step1/normalize.rs`.
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` directement sur PTY (906 listés : 904 passés, 2 ignorés, 0 échec) et `cargo build --release -p workflow-server -p workflow-cli` verts.

- [2026-12-30] - **Correctifs console frontend** :
  - `assets/web/static/utils.js` : verrou `hide.bs.toast` dans `showNotification` pour empêcher deux `hide()` Bootstrap 5.3.5 concurrents (double-clic croix ou course autohide) ; `hidden.bs.toast` retire le toast puis libère l'instance une seule fois, supprimant le `TypeError: Cannot read properties of null (reading 'classList')`.
  - `assets/web/static/utils/ErrorHandler.js` + `assets/web/static/main.js` : listeners globaux `error`/`unhandledrejection` centralisés dans `ErrorHandler` (suppression des logs triplés et de l'appel `handleApiError('uncaught-error')`) ; `describeError` durcit les messages (`error` nul/chaîne/objet) ; le bruit `message channel closed` des extensions reste filtré.
  - `assets/web/static/csvDownloadMonitor.js` + `assets/web/static/soundManager.js` : logs de polling/initialisation/préchargement rétrogradés en `console.debug`, dump de fonction supprimé, préchargements dédupliqués, complétion CSV conservée en `console.info`.
  - Validation : `node --input-type=module --check` sur les 5 fichiers, test Node avec faux DOM/Toast (double `hide()` sans exception, `handleApiError` sur valeurs invalides, rejet/origine extension) et `cargo test -p workflow-server --lib` (61 passés) verts.

- [2026-12-23] - **Remédiation audit backend — Lot 2 5b (`AUD-BE-47`, `53`)** :
  - `AUD-BE-47` (`post/a2.rs`, `post/run.rs`) : `A2OcrRuntime` ne conserve `HardwareLock` qu'après chargement complet des deux moteurs CUDA ; un échec libère le verrou avant le repli CPU. `collect_ocr_evidence` extrait les 12 frames hors du `Mutex` (cache `Rc`, frames préchargées empruntées, extraction séquentielle/parallèle possédée), vérifie le minimum de frames puis verrouille le runtime pour l'OCR. Chaque décision A2 reçoit un `details.reason_code` additif ; `triage_reviews` et `apply_emission_prior` ne matchent plus le texte français. Les segments keyframés ou les échelles hétérogènes court-circuitent avant `band_candidates`, y compris `prepare_band_candidates` en overlap.
  - `AUD-BE-53` (`qa/cache.rs`, `qa/mod.rs`, `qa/source_logo.rs`, `qa/stage0.rs`, `post/detect.rs`) : cache QA version 13 ; le sidecar de mission explicite et la découverte `find_mission_sidecar(video, project)` entrent dans l'empreinte ; le hash des crops de référence ne dépend plus du chemin absolu (chemin logique + contenu). `source_logo::run_with_tools` transmet `options.ffmpeg`/`options.ffprobe` à `overlay::read_mask_with`. `parse_black_freeze` apparie les événements `freezedetect` ligne par ligne ; `template_a6` exige un calque actif `sdm.png` dans la composition et suit D-080 via le sidecar (`requested` exclusivement `sdm.png`, hors `no_logo`) ; `check_mission` ne renvoie `pass` sur `review` que si les seuls manques sont `known_absent` sans autre `reason` ; `probe_specs` effectue un seul `ffprobe` via `probe_video_with_audio`.
  - Tests dédiés : codes de raison structurés (triage + prior), court-circuit A2 sans appel `ffmpeg`, libération du verrou sur échec CUDA, décodage OCR hors mutex, cache sidecar explicite/dossier vidéo, hash de références déplacées, binaires configurés dans `source_logo`, gel séquentiel, `template_a6` calque actif/mission/`no_logo`, `mission_overlays` `review` + `known_absent` + autre raison, `ffprobe` unique.
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (904 listés : 902 passés, 2 ignorés, 0 échec), `cargo build --release -p workflow-server -p workflow-cli` et `git diff --check` verts. Documentation `docs/pipeline/{09-post-step8,10-qa}.md`, `AGENTS.md`, `.agents/rules/pipeline-standards.md`, `docs/exploitation/TESTS-ET-PARITE.md`, `memory-bank/progress.md`, `memory-bank/decisionLog.md` (D-093) alignés. `runtime/`, `/mnt/cache` et `config/config.toml` non modifiés.

- [2026-12-23] - **Remédiation audit backend — Lot 1 (`AUD-BE-10`, `12`, `20`)** :
  - `AUD-BE-10` : `run()` retourne `Result<ExitCode>` borné dans `1..=255` sans `std::process::exit` ; `normalized_path` canonicalise le plus long ancêtre existant puis normalise lexicalement.
  - `AUD-BE-12` : validation `a1_margin`/`a2_margin`, `default_timeout_s`, `a2_ocr_threads`, `confidence_weight` ; CLI découpé en `cli.rs` + `commands/*` avec tests de garde-fous ; `start-rust.sh` dérive l'URL de `WORKFLOW_SERVER_PORT`.
  - `AUD-BE-20` : secrets absents de `cmdline` (`curl -K -`, assignations shell), nettoyage PID/processus au timeout, vérification d'identité avant signal, parsing `workflow-server --check`.
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (testés), build release `workflow-server`/`workflow-cli`, `git diff --check` verts.

- [2026-12-23] - **Remédiation audit backend — Lot 2 5a (`AUD-BE-31`, `33`, volet `mouthOpen` de `AUD-BE-32`)** :
  - `AUD-BE-31` : STEP3 utilise une sonde `ffprobe` unique (audio + durée + `r_frame_rate`), écrit `fps`/frames au FPS réel, stream le PCM16 par blocs avec `stderr` drainé en thread et journalise `<stem>_audio.json`.
  - `AUD-BE-33` : STEP4 utilise `-fps_mode passthrough` sans `-r`, capture/draine `stderr` dans les erreurs FFmpeg, complète `total_frames_processed` en fin d'écriture avant `fsutil::publish` (`sync_parent`), normalise l'entrée `TFLITE_INT8` en `[-1, 1]`, neutralise les dimensions nulles et apparie globalement les paires détection/objet dans `Tracker`.
  - `AUD-BE-32` (`mouthOpen`) : décision de parité D-092 documentée dans `parity/DRIFT.md` — le schéma ARKit 52 exporté n'a pas `mouthOpen` ; `mouth_activity = (mouthShrugUpper + mouthShrugLower) / 3` reste exactement la valeur de la fixture `face_pan.json`, test dédié.
  - Tests : `cargo test -p workflow-steps step3/step4 --lib` verts (probe unique, PCM stream, FPS non standard, args ffmpeg, patch JSON, INT8, dimensions nulles, appariement, `mouthOpen`).

- [2026-12-23] - **Remédiation audit backend — Lot P2-3 ingestion, serveur et persistance async (`AUD-BE-11`, `15`, `16`, `19`)** :
  - `AUD-BE-11` : `HardwareConfig::default()` place le verrou hors de `/tmp` (`$XDG_RUNTIME_DIR/workflow-rs-hw.lock`, sinon `/run/user/$UID/workflow-rs-hw.lock`, repli `/tmp` documenté avec avertissement au premier usage) ; `HardwareLock::acquire` ouvre avec `O_NOFOLLOW`, refuse les liens symboliques et recommence si le chemin désigne un autre inode que le descripteur verrouillé (tests lien symbolique + PID). `config/config.toml` reste inchangé (`inventaire` non modifié) et un `hardware.lock_path` explicite reste prioritaire. `download.rs::finalize_download` déporte `sync_parent` dans `spawn_blocking`.
  - `AUD-BE-15` : `url.rs::split_host_port` conserve les crochets des IPv6 littérales (`http://[::1]:8080/...`) et retire toujours les ports par défaut ; `decode_double_encoded` ne percent-décode une URL entière que si celle-ci commence par `http%3A`/`https%3A`, préservant `%3B`/`%26` dans les valeurs de paramètres (tests IPv6, `%26`, URL encodée complète).
  - `AUD-BE-16` : toutes les opérations SQLite de `service.rs` déclenchées depuis Tokio (`check_once`, `dry_run`, recherche d'échec R2, mises à jour de succès/échec) passent par `history_task`/`spawn_blocking` ; `used_fallback` n'est vrai que si l'URL réussie diffère de `plan.url` (test repli tenté puis R2 réussi) ; `DownloadRecord` suit `fallback_url` (champ `#[serde(skip)]`) pour `tracked_urls()` (tests) ; `history.rs` écrit les échecs/origines en UTC RFC 3339, calcule le cooldown en `DateTime<Utc>` et relit les anciens timestamps naïfs via le fuseau local (tests DST/legacy) ; `service.rs`, `tracker.rs` et `webhook.rs` passent à `parking_lot::Mutex`.
  - `AUD-BE-19` : `POST /run_custom_sequence` refuse en `400` les listes vides ou en doublon (comparaison après normalisation de casse) et `finish_step` compte chaque fin d'étape sans déduplication par `StepKey` (tests HTTP et état) ; les 18 `Regex` de `ProgressParser` sont compilées une fois via `OnceLock` (test de partage) ; `rotate_log` ajoute le suffixe numérique au nom complet (`<nom>.1`) et conserve cinq archives `.1`..`.5` (tests rotation).
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (864 listés : 862 passés, 2 ignorés, 0 échec), `cargo build --release -p workflow-server -p workflow-cli` et `git diff --check` verts. Documentation `docs/guide/architecture.md`, `docs/crates/{workflow-core-schema,workflow-ingest,workflow-server,workflow-tpu}.md`, `docs/architecture/API-HTTP.md`, `docs/exploitation/{MONITORING,TESTS-ET-PARITE}.md`, `docs/pipeline/00-vue-ensemble.md`, `docs/lots/LOT-5-ORCHESTRATOR.md`, `README.md`, `.agents/` et memory-bank alignés. `runtime/`, `/mnt/cache` et `config/config.toml` non modifiés.

- [2026-12-23] - **Remédiation audit backend — Lot P2-2 archives, verrou/processus, post et vision (`AUD-BE-26`, `27`, `29`, `40`, `48`, `49`, `52`)** :
  - `AUD-BE-26` : `step1/archive.rs` ignore les dossiers TAR normaux (hors `security_issues`, test dédié) sans toucher à la parité `D-016` (`.7z` refusé, `.tar.gz`/`.bz2`/`.xz` exclus du scan) ; `unrar` tourne dans son propre groupe, est enregistré dans `ChildGuard` et est tué (groupe + PID) avant `wait_with_output` sur `QuotaExceeded`/`Failed` (test de bombe RAR borné en temps).
  - `AUD-BE-27` : `resize_filter` reste étiré `1920×1080` (`D-088`) ; `run_step1` n'acquiert `HardwareLock` que par archive au moment de la normalisation GPU, nettoie le projet extrait et laisse l'archive non marquée/non supprimée si le verrou échoue (test dédié) ; `sanitize.rs` borne les composants à 255 **octets UTF-8** avec troncature sur frontière de caractère (test accents + extension).
  - `AUD-BE-29` : `step2/windows.rs::write_scenes_csv` passe par `workflow_core::fsutil::write_atomic` (`sync_all` + publication, test sans résidu `.tmp`) ; l'avertissement FPS de `step2/mod.rs` renvoie vers `workflow-cli step1 normalize-only`.
  - `AUD-BE-40` : `process.rs` remplace le `_exit` immédiat par un self-pipe + thread dédié qui signale les groupes d'enfants (`SIGTERM`), attend une grâce de 5 s (avec reap des enfants directs pour ne pas confondre zombie et processus vivant), escalade en `SIGKILL`, puis quitte en `128 + signal` ; `ChildGuard::terminate` signale groupe + PID et `process_group(0)` est généralisé aux `ffmpeg`/`unrar` longs (STEP1–4, post detect/overlay) ; tests groupe/petit-enfant, enfant ignorant `SIGTERM`, fin gracieuse rapide. `template.rs::raw_project` écrit des chemins relatifs portables (`../docs/...`) et `probe` accepte `format.duration` en repli ; `retention.rs::is_safe_root` canonicalise `$HOME`/cwd, normalise les `/` finaux, détecte les liens symboliques et refuse `/media` et `/root` (tests dédiés).
  - `AUD-BE-48` : `post/detect.rs` vérifie `output.status.success()` de `cropdetect` (échec remonté en revue A1), refuse les dimensions nulles avant division, et enregistre `band_candidates_with_options`/`native_letterbox` dans `ChildGuard` avec groupe dédié et arrêt propre sur erreur de lecture.
  - `AUD-BE-49` : `post/a1.rs` borne la fenêtre `cropdetect`/`native_letterbox` à `[segment.start, segment.end]` via `analysis_window` ; les segments `< 0,2 s` passent en revue, les segments courts ne débordent plus sur le suivant (tests 0,2–0,35 s).
  - `AUD-BE-52` : `vision/logo_detector.rs` utilise `TensorRef` sans cloner `self.input` par frame ; `source_logo.rs::alias_matches` exige un séparateur après un alias préfixe (`66merde.mp4` rejeté) ; `dino.rs` lit le seuil du probe dans `[0,1]` au lieu de le figer à `0,50` (validation extraite, tests) ; `frame.rs::resize_bilinear` retourne `Result` et refuse les dimensions nulles (appelants QA/OCR adaptés).
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (853 listés : 851 passés, 2 ignorés, 0 échec), `cargo build --release -p workflow-server -p workflow-cli` et `git diff --check` verts. Documentation `docs/pipeline/{01-step1-extraction,02-step2-scenes,09-post-step8,10-qa}.md`, `docs/exploitation/{RETENTION,TESTS-ET-PARITE}.md`, `docs/guide/architecture.md`, `docs/lots/LOT-6-STEP1.md`, `AGENTS.md` et `memory-bank/activeContext.md`. `runtime/`, `/mnt/cache` et `config/config.toml` non modifiés.

- [2026-12-23] - **Remédiation audit backend — Lot P2-1 parsing, encodage et rapports (`AUD-BE-08`, `09`, `22`, `35`, `36`)** :
  - `AUD-BE-08` : `mission.rs::extract_lot` exige désormais un `lot` isolé (frontières de mot, séparateurs espace/`#`/`_`/`-`/`:`) et conserve le repli « nombre en tête de dossier » (`Pilote Ep 2 - Lot 136` → `136`) ; `decode_encoded_words` décode Q/B en `Vec<u8>` sans slicing UTF-8 puis convertit selon le charset (`utf-8`, `iso-8859-1`/`latin1`, `windows-1252`/`cp1252`). Tests : frontières, faux positifs `complot`/`lotissement`, charsets Latin-1/Windows-1252, `=aé` sans panique.
  - `AUD-BE-09` : `workflow-bridge/src/cuts.rs` utilise `workflow_core::split_csv_line` (timecodes quotés à virgule + BOM) ; `workflow-ingest/src/email.rs` lit `boundary`/`charset` sans tenir compte de la casse, décode QP/base64 en octets puis convertit selon le charset (UTF-8, Latin-1, Windows-1252). Tests : timecodes `"00:00:02,120"`, `BOUNDARY=`, base64 Latin-1, QP Windows-1252.
  - `AUD-BE-22` : retrait de la dépendance morte `thiserror` de `workflow-schema` ; `round_to` formate dans un buffer pile de 1536 octets et parse depuis `&str` sans allocation (précision bornée à 1074 décimales utiles, identité au-delà), parité bit à bit vérifiée avec le formatage de référence sur valeurs négatives, extrêmes, sous-normales et précisions variées.
  - `AUD-BE-35` : `step5/batch.rs::matching_projects` filtre sur `file_name()` ; le statut `Succès:`/`Échec:` est décidé par projet selon l'apparition d'échecs dans `report.failures`.
  - `AUD-BE-36` : `step6.rs::parse_csv_segments` utilise `split_csv_line` (BOM, guillemets, virgule décimale), `find_docs_dirs` filtre sur `file_name()`, le statut `Succès:`/`Échec:` est conditionné aux échecs du projet, et `load_index` retourne `Result` pour remonter lecture/JSON invalides dans `analyze_manifest_value`.
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (834 passés, 2 ignorés, 0 échec), `cargo build --release -p workflow-server -p workflow-cli` et `git diff --check` verts. Documentation `docs/crates/{workflow-core-schema,workflow-bridge,workflow-ingest}.md`, `docs/pipeline/{05-step5-reduction,06-step6-ae}.md` et `memory-bank/activeContext.md`. `runtime/`, `/mnt/cache` et `config/config.toml` non modifiés.

- [2026-12-23] - **Remédiation audit backend — Lot 7 TPU & chaîne d'approvisionnement (`AUD-BE-21`, `AUD-BE-07`)** :
  - `AUD-BE-21` : `workflow-tpu/src/session.rs` met en cache process-global les bibliothèques (`OnceLock<Mutex<HashMap<PathBuf, &'static Library>>>`, `Box::leak`, aucun `dlclose`), marque `Library::symbol` `unsafe fn` avec contrat ABI documenté et `unsafe impl Send/Sync for Library`. `Session::open` détecte PCIe/USB via `edgetpu_list_devices` (repli PCIe), `Session::open_with_device` force un type, `Session::edgetpu_device_type()` l'expose ; `invoke` destructure `self` sans cloner `self.outputs`. `lib.rs` réexporte `EdgetpuDeviceType`/`EDGETPU_APEX_PCI`/`EDGETPU_APEX_USB` ; le spike accepte `--edgetpu-device auto|pcie|usb` et affiche `edgetpu_device`. Tests : cache de handle, résolution explicite/détectée/repli, API unsafe.
  - `AUD-BE-07` : `assets/models/native/manifest.toml` (versionné, embarqué via `include_str!`) fige taille + SHA-256 de 30 bibliothèques (runtime CPU `vendor/`, runtime GPU du venv, providers `shared/cuda/tensorrt`, 25 `.so` `nvidia/*/lib`). `vision/native_runtime.rs` vérifie le runtime avant tout chargement (`init_ort`/`init_ort_with_cuda`, cache par processus, échec fermé si runtime non listé, taille/SHA-256/provider/CUDA absents ou runtime CPU demandé en CUDA). `workflow-cli config verify-native` contrôle STEP2, STEP3 (ECAPA CPU) et OCR A2 (dédupliqué par chemin) ; `scripts/switch-rust.sh check` l'intègre ; `scripts/hash-native-libs.py --write|--check` régénère/contrôle le manifeste depuis `config/config.toml`. `ort = "=2.0.0-rc.10"` reste épinglé avec plan de sortie de RC dédié ; l'absence de CI distante est documentée comme décision de gouvernance (porte de sortie manuelle + `cargo audit` lorsque disponible, non installé sur la machine de référence).
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (823 listés : 821 passés, 2 ignorés), build release `workflow-server`/`workflow-cli`, `workflow-cli --config config/config.toml config verify-native` (STEP2 29 bibliothèques, STEP3 1, OCR A2 déjà contrôlé ; ~2,7 s en release), `config check` et `python3 scripts/hash-native-libs.py --check` verts. Documentation : `docs/exploitation/DEPENDANCES-NATIVES.md`, `docs/crates/workflow-tpu.md`, `docs/guide/{demarrage,cli}.md`, `docs/exploitation/{TESTS-ET-PARITE,MONITORING}.md`, `docs/pipeline/{02-step2-scenes,09-post-step8}.md`, `docs/README.md`, `AGENTS.md`, `memory-bank/decisionLog.md` (D-091) et `memory-bank/activeContext.md`. `runtime/`, `/mnt/cache` et `config/config.toml` non modifiés par ce lot.

- [2026-12-23] - **Remédiation audit backend — Lot 6 finalisation, STEP8 & post (`AUD-BE-38`, `39`, `43`, `45`, `46`)** :
  - `AUD-BE-38` : `step7.rs` place la garde `ARCHIVES_DIR` avant tout archivage, copie ou publication (refus sans effet de bord), trie `find_projects_to_finalize`, ne supprime la source que si l'archivage et l'écriture des CSV synthétiques ont réussi, déplace `<stem>_ae.json` dans `docs/` via `workflow_schema::AE_SUFFIX`, et base `details.copied` sur les copies effectives. Tests : tri, refus sous archives, échec d'archivage/CSV conservant la source, déplacement `_ae.json`, `details.copied`.
  - `AUD-BE-39` : `step8.rs` lit le log de progression par offset (`read_appended` : `File::seek` + lecture des octets ajoutés, remise à zéro si tronqué), remplace le `HashSet` global par un compteur d'occurrences exactes plafonné (`MAX_TAILED_LINES = 8192` lignes distinctes), escalade un signal reçu juste après `spawn` (`interrupt_escalation`, `terminate_group_with_grace`) sans `std::process::exit`, remonte `CliOutcome.interrupted` avec rapport STEP8 code `143`, et sépare le nettoyage des drivers `.jsx` et des logs `.log` via `prune_old_files`. Tests : offset/troncature, occurrences exactes et borne, séparation `.jsx`/`.log`, timeout, post-traitement.
  - `AUD-BE-43` : `post/a7.rs` délègue `pix_fmt_has_alpha` à `media`, `probe_mov` effectue une seule sonde `ffprobe` (vidéo, audio, durée) sans `audio_stream_present`, `insert_assets` n'étend `comp.duration` et `work_area` que pour une end-card réellement insérée (`inserted_tail`) et inclut `max_item_id` dans `next_id`. Tests : sonde unique/alpha partagé, end-card insérée vs `skipped`, `next_id` avec item 5000.
  - `AUD-BE-45` : `post/run.rs` supprime le repli `starts_with(stem)` de `find_docs_file`, calcule `duration_coherent` et `mission_tail` sur `main_s = max(segment.end)` et encadre chaque projet par `catch_unwind` (`run_post_project_guarded`) pour convertir une panique worker en échec local sans empêcher `POST_DONE`. Tests : appariement exact `Extrait 1` vs `Extrait 10`, durée sur segments chevauchants, panique worker en séquentiel et en parallèle.
  - `AUD-BE-46` : `post/ecproj.rs` lit les vecteurs/keyframes 2D (`read_vec3`, `z = 0`), corrige `null_parent` quand le parent n'a pas de `Transform`, expose `Segment.scale_y` et l'utilise dans `project_bbox` et `parent_info` (projection et offsets parents). Tests : propriétés/keyframes 2D, `Scale` X/Y distincts, `null_parent` réel, `vec3` 2D.
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (815 listés : 813 passés, 2 ignorés), build release `workflow-server`/`workflow-cli` verts. Documentation `docs/pipeline/{07-step7-finalisation,08-step8-effectcraft,09-post-step8}.md` et `memory-bank/activeContext.md` alignée ; `runtime/`, `/mnt/cache` et `config/config.toml` non modifiés par ce lot.

- [2026-12-23] - **Remédiation audit backend — Lot 5 parité STEP3 (`AUD-BE-30`)** :
  - `step3/cluster.rs` : `ahc_labels` passe de la matrice dense `N×N` avec scan global `O(N³)` à une chaîne de plus proches voisins (`nearest-neighbor chain`) en `O(N²)` sur matrice condensée `N(N-1)/2` en `f64`, alignée sur le linkage average SciPy/fastcluster (préférence de l'élément précédent en cas d'égalité, fusion vers l'emplacement de droite). La coupe au seuil strict `previous_float(threshold)` est appliquée via une union-find sur les fusions sous le seuil (hauteurs monotones par branche), avec conservation du plus petit indice d'origine comme étiquette. Mesure de `N` : 62 fenêtres (`vox_2spk`), 375 (`real_244`), 378 (`real_245`) ; la matrice condensée reste `O(N²)` (≈215 Mio pour 7 500 fenêtres d'une heure de parole, moitié de l'ancienne matrice pleine).
  - Retrait des paramètres morts `max_speakers` et `min_cluster_embeddings` de `Step3Config`, `Step3Options`, `ClusterConfig`, `config/config.toml` et `config/env.map.toml` : le script Python legacy les ignorait déjà (la fixture `real_245` produit 6 locuteurs malgré l'ancienne valeur `max_speakers = 5`), leur câblage aurait cassé la parité.
  - Tests : oracle dense `O(N³)` sur embeddings continus, cas où la chaîne fusionne au-dessus du seuil avant une paire plus proche (vérifie que la coupe ne s'arrête pas prématurément), doublons conservant le plus petit indice.
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (796 listés : 794 passés, 2 ignorés), build release `workflow-server`/`workflow-cli`, `config check` avec le TOML versionné et exécution STEP3 CPU de `vox_2spk` sur copie `/tmp/opencode` (JSON relu identique à `parity/fixtures/vox_step3/expected/vox_2spk_audio.json`) verts. Documentation `docs/pipeline/03-step3-audio.md` et `memory-bank/activeContext.md` alignée ; `runtime/` et `/mnt/cache` non modifiés.

- [2026-12-23] - **Remédiation audit backend — Lot 4 étapes amont (`AUD-BE-25`, `28`, `34`, `51`)** :
  - `AUD-BE-25` : `step1/normalize.rs` génère un temporaire unique par source (`<stem>.<ext>.temp_normalize.<pid>.<séquence>.mp4`) au lieu de `<stem>.temp_normalize.mp4` ; une collision de destination est détectée avant l'encodage et classée non réessayable, le repli CPU n'étant déclenché que sur échec d'encodage GPU (`NormalizeOutcome::GpuFailed`). Tests d'unicité, de collision sans repli et de repli CPU unique sur échec NVENC.
  - `AUD-BE-28` : `step2/mod.rs` valide `stride == window - 2 * padding` ; en cas d'échec d'envoi ou d'inférence, `ffmpeg` est arrêté, `stderr` drainé, le thread d'inférence joint et `result_rx` vidé par `finish_inference` pour restituer l'erreur réelle (CUDA/OOM) au lieu du message de canal fermé. Tests de l'invariant, de propagation d'erreur, de panique et de collecte des prédictions.
  - `AUD-BE-34` : `step5/video.rs::write_output` passe par `fsutil::create_hidden_temp` + `sync_all` + `fsutil::publish` (nettoyage sur erreur) ; le chemin rapide `FastObject` conserve les valeurs brutes comme le chemin `Value` (identifiants/nombres sous forme de chaîne, éléments non objets ignorés) et partage `process_tracked_object`, donc `speaking_sources.audio == {}` remet `active_speakers` à `[]`. Tests d'écriture atomique et de parité rapide/lent.
  - `AUD-BE-51` : `vision/ocr.rs` filtre `DET_MIN_SIZE` avant de plafonner à `DET_MAX_CANDIDATES` les boîtes retenues, borne la largeur CTC (`REC_MAX_WIDTH = 2048`) et ne retombe plus silencieusement sur CPU dans `build_session` ; `post/a2.rs::A2OcrRuntime` effectue le repli CPU explicitement après destruction des sessions CUDA et libère le `HardwareLock` avant le rechargement. Tests du plafond après filtrage et de la borne de largeur.
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (793 listés : 791 passés, 2 ignorés), build release `workflow-server`/`workflow-cli` verts. Documentation `docs/pipeline/{01-step1-extraction,02-step2-scenes,05-step5-reduction,09-post-step8,10-qa}.md` et `memory-bank/activeContext.md` alignée.

- [2026-12-23] - **Remédiation audit backend — Serveur & cycle de vie des processus (`AUD-BE-17`, `18`)** :
  - `AUD-BE-17` : `runner.rs` remplace les `child.start_kill()` (deadline de terminaison et erreur `try_wait`) par `terminate_pid_force(pid)` sur le groupe de processus ; sur erreur `try_wait`, le journal est écrit puis finalisé (`log_writer.finish().await`) et le PID est nettoyé. `sequence.rs` ajoute la garde RAII `SequenceGuard` qui appelle `complete_sequence` en erreur si `run_sequence` panique ou est annulée, libérant `sequence_running`. Test de timeout avec petit-enfant dans le même groupe (SIGKILL du groupe) et tests de la garde de séquence.
  - `AUD-BE-18` : `http.rs` exécute `nvidia-smi` avec un timeout de 2 s (processus tué à l'échéance) et un cache mémoire TTL de 5 s (`GpuMetricsCache`), et déporte `monitor_status_json()` dans `spawn_blocking` pour `/api/csv_monitor_status`. `sequence.rs` déporte `db.record_sequence` dans `spawn_blocking`. Tests cache/TTL, timeout de commande et sortie rapide.
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (782 listés : 780 passés, 2 ignorés), build release `workflow-server`/`workflow-cli` verts. Documentation `docs/crates/workflow-server.md`, `docs/architecture/API-HTTP.md`, `docs/exploitation/MONITORING.md` et `memory-bank/activeContext.md` alignée.

- [2026-12-23] - **Remédiation audit backend — Lot 2 P1 (configuration/isolation et ingestion email)** :
  - `AUD-BE-05` : `ResolvedPaths` intègre `email_db` (`email_proxy.db` vide/relatif résolu sous `paths.base`) et `Config::resolved_paths()` résout les chemins relatifs du TOML par rapport à `server.workdir` sans modifier les valeurs brutes ; `validate_isolation` contrôle aussi la base email et canonicalise le plus long ancêtre existant sans `create_dir_all` (validation pure pour `config check`/`show`). CLI, serveur, moniteur, étapes et post-traitement consomment `resolved_paths()` ; `panel_jsx`/`panel_config` et `mission_overlays` suivent `workdir` ; tests de résolution relative, d'isolation email hors base et d'absence de création de répertoires.
  - `AUD-BE-06` : `purge_retention` sélectionne uniquement `id`/`received_at` sur toute la table et supprime par transaction SQLite (plus de limite à 10 000 ni de `parse_body`) ; garde-fous HTTP partagés `workflow-ingest/src/http_safety.rs` (`PublicOnlyResolver`, IP littérales, 3 redirections) réutilisés par `download.rs` et `EmailProxyClient` ; plafond de réponse email à 4 Mio ; `sync` borné par deadline 15 s et coupe-circuit après 3 timeouts consécutifs ; cache TTL d'`index()` clé par limite ; repli global A7 filtré par `list_excluding_lots` pour ne pas relire les lots déjà chargés. Tests purge > 10 000 lignes, cache par limite, plafond de taille, refus IP privée, coupe-circuit et deadline.
  - `AUD-BE-14` : `extract_text` conserve récursivement les sous-parties `multipart/*` imbriquées avec priorité `text/plain` puis repli `text/html` ; tests `multipart/mixed` → `multipart/alternative` (texte et HTML seul).
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (776 listés : 774 passés, 2 ignorés), build release `workflow-server`/`workflow-cli`, `config check` et `config show` depuis `/tmp` avec `config/config.toml` verts. Documentation `docs/crates/workflow-core-schema.md`, `docs/crates/workflow-ingest.md` et `memory-bank/activeContext.md` alignée.

- [2026-12-23 00:00:00] - **Remédiation audit backend — Lot 1 P1** :
  - `AUD-BE-02` : `workflow-core/src/mission.rs` passe en repli ASCII (`to_ascii_lowercase`) pour `html_to_text`, `split_video_filename` et `strip_video_extension` ; tests avec `İ`, `ẞ`, `K`.
  - `AUD-BE-03` : `fsutil::hidden_temp_path` suffixé par PID + séquence `AtomicU64`, `create_hidden_temp` avec `OpenOptions::create_new(true)` et reprise sur collision ; `write_atomic` et les écritures STEP3/5/6 utilisent `create_hidden_temp` ; tests d'écritures concurrentes.
  - `AUD-BE-32` (volet CSV) + `AUD-BE-42` : helper RFC 4180 + BOM `workflow-core/src/csv.rs` (`split_csv_line`), adopté par `post/a4.rs` et `step4/speaking.rs` ; tests CSV quotés, timecodes à virgule et BOM. Volet P2 `mouthOpen` laissé ouvert.
  - `AUD-BE-44` : `post/overlay.rs` tient compte de `start_time` du calque dans `mov_source_window` (`TailOverlay` 8–20 s → source 0–12 s) et délègue l'alpha à `media::pix_fmt_has_alpha` (`gbrap*`, `ayuv*`, casse/espaces).
  - Validation : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (761 listés : 759 passés, 2 ignorés). Documentation `docs/crates/workflow-core-schema.md` et `docs/pipeline/10-qa.md` alignée.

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
- 904 tests unitaires listés (902 exécutés + 2 ignorés) ; pas de CI.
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
- Verrou matériel : `hardware.lock_path` (défaut `$XDG_RUNTIME_DIR/workflow-rs-hw.lock` ou `/run/user/$UID/workflow-rs-hw.lock`).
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
- Ne pas lancer deux étapes matérielles en parallèle (verrou `hardware.lock_path`, défaut `/run/user/$UID/workflow-rs-hw.lock`).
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
