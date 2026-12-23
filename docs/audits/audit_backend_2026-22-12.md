# Audit backend complet — `workflow-rs`

> **Corrections et arbitrages** : cet audit initial a été vérifié contre le code source dans [`contre-analyse_backend_2026-22-12.md`](contre-analyse_backend_2026-22-12.md). Pour la remédiation, les verdicts, sévérités et actions de ce document compagnon prévalent. Constats corrigés : `AUD-BE-07`, `12`, `26`, `27`, `39`, `43`, `44`, `47`, `50`, `53`.
>
> **Origine et méthode** : ce rapport reconstitue l'audit backend complet de `workflow-rs` à partir des **4 parties** produites par Gemini Web (`P1` : [audit_partie_1.md](partie_1_screenshots/audit_partie_1.md) retranscrit depuis 17 captures PNG ; `P2` : [audit_partie_2.md](partie_2/audit_partie_2.md) ; `P3` : [audit_partie_3.md](partie_3/audit_partie_3.md) ; `P4` : [audit_partie_4.md](partie_4/audit_partie_4.md)). Aucun accès direct au dépôt source n'a été utilisé et aucun constat n'a été inventé.
>
> **Harmonisation appliquée** :
> - Échelle unique de sévérité : **`P0 — Critique`**, **`P1 — Haute`**, **`P2 — Moyenne`** (en cas de divergence entre parties, la sévérité la plus élevée est retenue ; détail en [Annexe](#8-annexe--journal-de-fusion-et-arbitrages-de-sévérité)).
> - Identifiants continus : **`AUD-BE-01` à `AUD-BE-12`** conservés de la Partie 1, puis **`AUD-BE-13` à `AUD-BE-53`** pour les constats issus des Parties 2 à 4.
> - Chaque constat conserve sa traçabilité vers sa ou ses parties d'origine (`P1`–`P4`) et fusionne les détails uniques sans perte.

## 1. Résumé exécutif

L'architecture backend de `workflow-rs` repose sur des fondations Rust saines (séparation serveur/CLI, configuration TOML fermée, discipline d'isolation, primitives de durabilité et garde-fous SSRF de base dans `Downloader`). L'audit consolidé des 4 parties recense **53 constats** dédupliqués et harmonisés :

| Sévérité | Nombre | Exemples majeurs |
| --- | --- | --- |
| **P0 — Critique** | **8** | Exposition `worker_token` (`allow_remote`), pertes de données (`step1/normalize.rs`, `step1/archive.rs`, `step7.rs`), panique UTF-8 (`decode_quoted_printable`), TOCTOU `.part` (`download.rs`), deadlock `stdout`/`stderr` (`post/overlay.rs`), UB POSIX `LD_LIBRARY_PATH` multithread |
| **P1 — Haute** | **23** | Paniques UTF-8 (`mission.rs`), collisions temp (`fsutil.rs`, `step1/normalize.rs`), isolation `email_proxy.db`, rétention/sync `email.rs`, couplage venv Python/`ort` RC/CI, `multipart/*` imbriqués, groupe de processus/RAII (`workflow-server`), `nvidia-smi` sans timeout, Coral PCIe/FFI (`workflow-tpu`), `step2` erreur masquée, `step3` `ahc_labels` `O(N³)`, CSV quotés (`step4`, `post/a4`), `step5/video.rs`, `step7`, `step8`, `post/{a7,overlay,run,ecproj}`, `vision/ocr.rs` |
| **P2 — Moyenne** | **22** | `extract_lot` / RFC 2047, `cuts.rs` / MIME, `std::process::exit`, `HardwareLock` `/tmp`, CLI monolithe / bornes config, `url.rs` IPv6, SQLite/DST/`Mutex` (`workflow-ingest`), `workflow-server` détails, `switch-rust.sh`, `workflow-schema`, `step1`–`step6`, `process`/`template`/`retention`, `post/{a1,a2,detect}`, `vision`, `qa` |
| **Total** | **53** | `AUD-BE-01` à `AUD-BE-53` |

## 2. Périmètre consolidé et couverture

| Composant / Crate | Statut final | Détail du périmètre audité | Source(s) |
| --- | --- | --- | --- |
| `Cargo.toml`, `config/config.toml`, `env.map.toml` | **Audité** | Dépendances, versions, chemins, flags de production, secrets | `P1` |
| `scripts/start-rust.sh`, `assets/effectcraft/`, `assets/web/static/apiService.js` | **Audité (partiel côté assets)** | Lanceur interactif, `MediaSolution.jsx`, manifestes modèles, lecture du jeton côté frontend | `P1` |
| `scripts/switch-rust.sh` | **Audité (complet)** | Absent de `P1`, audité intégralement en `P2` | `P2` |
| `crates/workflow-core` | **Audité (complet)** | `config.rs`, `error.rs`, `fsutil.rs`, `isolation.rs`, `lock.rs`, `mission.rs`, `paths.rs` | `P1` |
| `crates/workflow-cli` | **Audité (complet)** | `src/main.rs` (16 sous-commandes, rétention, orchestration missions, runtime Tokio) | `P1` |
| `crates/workflow-bridge` | **Audité (complet)** | `main.rs`, `cuts.rs` (découpe CSV et dispatch manifeste) | `P1` |
| `crates/workflow-schema` | **Audité (complet)** | `Cargo.toml`, `round_to` | `P2` |
| `crates/workflow-tpu` | **Audité (complet)** | `session.rs`, `ffi.rs` | `P2` |
| `crates/workflow-ingest` | **Audité** *(voir réserve ci-dessous)* | `download.rs`, `email.rs`, `error.rs`, `history.rs`, `service.rs`, `tracker.rs`, `url.rs`, `webhook.rs` | `P1`, `P2` |
| `crates/workflow-server` | **Audité (complet)** | `runner.rs`, `sequence.rs`, `http.rs`, `state.rs`, `progress.rs`, `db.rs` | `P2` |
| `crates/workflow-steps` — `step1` | **Audité** | `mod.rs`, `normalize.rs`, `archive.rs`, `sanitize.rs` | `P3` |
| `crates/workflow-steps` — `step2` | **Audité** | `mod.rs`, `engine.rs`, `windows.rs` | `P4` |
| `crates/workflow-steps` — `step3` | **Audité** | `mod.rs`, `cluster.rs`, `ecapa.rs`, `mel.rs`, `vad.rs`, `yamnet.rs` | `P4` |
| `crates/workflow-steps` — `step4` | **Audité** | `mod.rs`, `speaking.rs`, `json.rs`, `engine.rs`, `image.rs`, `tracking.rs` | `P3` |
| `crates/workflow-steps` — `step5` | **Audité** | `video.rs`, `batch.rs` | `P3` |
| `crates/workflow-steps` — `step6` | **Audité** | `step6.rs` | `P4` |
| `crates/workflow-steps` — `step7` | **Audité** | `step7.rs` | `P4` |
| `crates/workflow-steps` — `step8` & utilitaires | **Audité** | `step8.rs`, `process.rs`, `template.rs`, `retention.rs` | `P3` |
| `crates/workflow-steps` — `post` | **Audité** *(voir réserve ci-dessous)* | `a1.rs`, `a2.rs`, `a4.rs`, `a7.rs` (complété entre `P2` et `P3`), `detect.rs`, `direct.rs`, `ecproj.rs` (`P3` + `P4`), `overlay.rs`, `run.rs`, `logo.rs` | `P2`, `P3`, `P4` |
| `crates/workflow-steps` — `vision` | **Audité** | `inference.rs`, `logo_detector.rs`, `ocr.rs`, `source_logo.rs`, `dino.rs`, `frame.rs` | `P3` |
| `crates/workflow-steps` — `qa` | **Audité** | `cache.rs`, `mod.rs`, `source_logo.rs`, `stage0.rs` | `P3` |

### Fichiers non explicitement confirmés ou sans constat cité

- `crates/workflow-steps/src/post/mod.rs`, `model.rs`, `parallel.rs` : listés comme manquants à la fin de `P3`, mais **non explicitement cités** dans le texte de `P4` (couverture exacte non vérifiable à partir des seuls rapports).
- `crates/workflow-steps/src/post/direct.rs` : mentionné dans l'en-tête de `P3` (`post/{a7, detect, direct, ecproj}`) sans constat associé.
- `crates/workflow-ingest/src/monitor.rs` : signalé tronqué dans `P1`, non cité dans `P2` (`webhook.rs` n'est mentionné qu'en `P2` pour `std::sync::Mutex`).
- `crates/workflow-steps/src/media.rs` : cité comme référence saine pour `pix_fmt_has_alpha` (`P2`, `P4`), sans fiche d'audit propre.

## 3. Points forts relevés

- **Découplage processus serveur / exécution** (`P1`) : `workflow-server` ne lie pas les étapes lourdes ni les FFI CUDA/Edge TPU et délègue à `workflow-cli`, isolant le tableau de bord des crashs natifs ou fuites mémoire.
- **Configuration typée et fermée** (`P1`) : `#[serde(deny_unknown_fields)]` sur toutes les structures TOML et validation stricte des surcharges d'environnement (les fautes de frappe dans `launcher.env` échouent explicitement au lieu d'être ignorées).
- **Durabilité disque sur les chemins de référence** (`P1`, `P3`) : `fsutil::write_atomic`, `Downloader::stream_to_part` et `step5/audio.rs` appliquent `flush` + `sync_all` avant `rename`, puis `sync_parent` (à généraliser aux fichiers signalés dans le plan).
- **Protection SSRF de base dans `Downloader`** (`P1`) : résolveur DNS dédié (`PublicOnlyResolver`), validation des IP littérales IPv4/IPv6 et politique de redirection bornée à 3 sauts avec revérification à chaque saut.
- **Concurrence SQLite maîtrisée sur `email.rs` / `history.rs`** (`P1`, `P2`) : `parking_lot::Mutex` (sans empoisonnement de verrou), `PRAGMA journal_mode=WAL`, `busy_timeout(30s)` et déport sur `tokio::task::spawn_blocking` pendant `EmailProxyClient::sync`.
- **Gardes RAII et drainage `stderr` existants réutilisables** (`P2`, `P4`) : `FinishGuard` dans `workflow-server/src/runner.rs` et drainage `stderr` dans un thread dédié dans `post/detect.rs` fournissent des modèles directement réemployables dans `sequence.rs` et `post/overlay.rs`.
- **Fidélité de `workflow-schema`** (`P2`) : crate propre et fidèle à l'arrondi Python (`round_to`), hors deux détails mineurs (`AUD-BE-22`).

## 4. Tableau de synthèse global (53 constats)

| ID | Sévérité | Composant | Localisation | Constat | Impact | Source(s) |
| --- | --- | --- | --- | --- | --- | --- |
| **AUD-BE-01** | **P0 — Critique** | Config / Serveur | `workflow-core/src/config.rs`, `workflow-server/src/http.rs`, `assets/web/static/apiService.js`, `.agents/skills/frontend-timeline-designer/SKILL.md` | Faux garde-fou `allow_remote` (`secret_key` inutilisé) ; `worker_token` injecté en clair dans `GET /` avec CSP `'unsafe-inline'` ; routes GET et `POST /api/performance/frontend` sans `authorize()` | Prise de contrôle des actions pipeline (`POST /run/*`, `POST /cancel/*`) si `allow_remote = true` sans proxy authentifiant ou via XSS | `P1`, `P2` |
| **AUD-BE-04** | **P0 — Critique** | `workflow-ingest` | `download.rs` | TOCTOU sur `.part` (`max_concurrent > 1`, repli `{stem}_1000{suffix}`), pas de plafond d'octets, reprise `InvalidPayload` / `Content-Range` défaillantes, SSRF classé `Network`, `dl=0` fragile, `sanitize_filename` tolère `.`/`..` | Corruption silencieuse d'archives, saturation disque, échec permanent sur `.part` corrompu, altération de signatures R2 | `P1`, `P2` |
| **AUD-BE-13** | **P0 — Critique** | `workflow-ingest` | `email.rs` (`decode_quoted_printable`) | Slicing UTF-8 sur index d'octet (`&input[index + 1..index + 3]`) | Panique runtime sur certains emails `quoted-printable` contenant des caractères multi-octets (ex. `=aé`) | `P2` |
| **AUD-BE-23** | **P0 — Critique** | `workflow-steps` (`step1`) | `step1/normalize.rs` | Suppression du fichier source (`remove_if_exists(video_path)`) *avant* `move_file` du fichier normalisé | **Perte définitive de la vidéo source** si `move_file` échoue ou est interrompu | `P3` |
| **AUD-BE-24** | **P0 — Critique** | `workflow-steps` (`step1`) | `step1/archive.rs` | Erreurs par membre ignorées (`continue`) dans ZIP/TAR/RAR avec retour `Ok((_, true))` | Archive partiellement corrompue marquée traitée puis **supprimée** (`delete_archive = true`) | `P3` |
| **AUD-BE-37** | **P0 — Critique** | `workflow-steps` (`step7`) | `step7.rs` | `fs::remove_dir_all(&output_project_dir)` exécuté *avant* `copy_tree` | **Destruction définitive** d'un projet déjà finalisé dans `/mnt/cache` si la copie échoue | `P4` |
| **AUD-BE-41** | **P0 — Critique** | `workflow-steps` (`post`) | `post/overlay.rs` (`sample_mov_bounds`) | Lecture de `stdout` sans drainer `stderr` dans un thread séparé ; absence de `ChildGuard` | **Deadlock permanent** si `ffmpeg` remplit le tampon `stderr` (64 Kio) sur un `.mov` bruité ou corrompu | `P4` |
| **AUD-BE-50** | **P0 — Critique** | `workflow-steps` (`vision`, `step2`, `step3`, `post`) | `vision/inference.rs`, `step2/engine.rs`, `step3/ecapa.rs`, `vision/logo_detector.rs`, `post/logo.rs` | `env::set_var("LD_LIBRARY_PATH", ...)` à chaud en multithread ; préchargement CUDA dupliqué sans `OnceLock` (fuites `dlopen`) ; `ORT_INIT` fragmenté ; `init_ort` sans CUDA | **Comportement indéfini (UB POSIX)** lors d'appels concurrents, fuites de handles `dlopen` et initialisation ORT/CUDA incohérente | `P3`, `P4` |
| **AUD-BE-02** | **P1 — Haute** | `workflow-core` | `mission.rs` (`html_to_text`, `split_video_filename`, `strip_video_extension`) | Slicing UTF-8 après `.to_lowercase()` modifiant la longueur en octets (`İ`, `ẞ`, `K`) | Panique à l'exécution (`workflow-cli` STEP2–STEP8, `post run`, `email audit`) sur un seul email | `P1` |
| **AUD-BE-03** | **P1 — Haute** | `workflow-core` | `fsutil.rs` (`hidden_temp_path`, `write_atomic`) | Collision de fichier temporaire `.{name}.tmp.{pid}` entre threads et ouverture via `File::create` (sans `create_new`) | Corruption silencieuse ou `ENOENT` au `rename` en multi-thread (`post run`, `qa run`, Axum) | `P1` |
| **AUD-BE-05** | **P1 — Haute** | `workflow-core` / Config | `isolation.rs`, `config.rs`, `workflow-cli/src/main.rs`, `config/config.toml` | `email_proxy.db` non isolé sous `paths.base` ; chemins relatifs cassants hors racine ; `create_dir_all` en mode `check`/`show` | Écriture hors périmètre d'isolation, échec immédiat depuis `/tmp`, effet de bord disque en lecture seule | `P1` |
| **AUD-BE-06** | **P1 — Haute** | `workflow-ingest` / CLI | `email.rs`, `workflow-cli/src/main.rs` | `purge_retention` bloqué > 10 000 lignes (parse RAM + N `DELETE`) ; relectures répétées ; `sync` séquentiel sans coupe-circuit ; client HTTP sans SSRF/plafond ; cache TTL `index(limit)` incohérent | Croissance illimitée de la base, blocage de STEP2/STEP8 jusqu'à 250 s, réponse tronquée sur `index(50)` | `P1`, `P2` |
| **AUD-BE-07** | **P1 — Haute** | Supply Chain / Ops | `Cargo.toml`, `config/config.toml`, `AGENTS.md` | Couplage au venv Python `/mnt/venv_ext4` non hashé, `ort = "=2.0.0-rc.10"` épinglé en RC, absence de CI | Fragilité runtime externe non contrôlée SHA-256 et absence de garde-fou `fmt`/`clippy`/`test`/`audit` | `P1` |
| **AUD-BE-14** | **P1 — Haute** | `workflow-ingest` | `email.rs` (`extract_text`) | Sous-parties `multipart/*` imbriquées ignorées | Corps vide sur tout email `multipart/mixed` (pièces jointes) contenant un `multipart/alternative` | `P2` |
| **AUD-BE-17** | **P1 — Haute** | `workflow-server` | `runner.rs`, `sequence.rs` | `child.start_kill()` ne tue pas le groupe de processus (+ `log_writer.finish()` sauté sur erreur `try_wait`) ; `run_sequence` sans garde RAII | Processus enfants (`ffmpeg`, `effectcraft-cli`) orphelins ; verrouillage permanent (`409 Conflict`) en cas de panique | `P2` |
| **AUD-BE-18** | **P1 — Haute** | `workflow-server` | `http.rs`, `sequence.rs` | `nvidia-smi` exécuté sans timeout ni cache TTL ; `csv_monitor_status` et `db.record_sequence` appellent SQLite en synchrone sur des fonctions async | Épuisement du pool `spawn_blocking` si le driver GPU fige ; blocage des workers Axum | `P2` |
| **AUD-BE-21** | **P1 — Haute** | `workflow-tpu` | `session.rs`, `ffi.rs` | `EDGETPU_APEX_PCI` codé en dur ; `Library::symbol` non `unsafe` ; `dlclose` dans `Library::drop` ; `self.outputs.clone()` à chaque `invoke` | Coral USB inutilisable, brèche d'hygiène FFI, crashs potentiels au `dlclose`/`dlopen` C++, allocation par inférence | `P2` |
| **AUD-BE-25** | **P1 — Haute** | `workflow-steps` (`step1`) | `step1/normalize.rs` | Temp file `<stem>.temp_normalize.mp4` sans extension source/ID unique sous `rayon` ; repli CPU sur collision de nom | Corruption simultanée si `clip.avi` et `clip.mkv` coexistent ; réencodage CPU inutile | `P3` |
| **AUD-BE-26** | **P1 — Haute** | `workflow-steps` (`step1`) | `step1/archive.rs` | `extract_tar` classe les dossiers normaux en `security_issues` ; `.7z` scanné mais non supporté (`.tar.gz`/`.bz2`/`.xz` exclus) ; `unrar` non tué sur `QuotaExceeded` | Faux positifs sécurité sur tout `.tar` ; boucle d'échec permanente sur `.7z` ; blocage sur bombe RAR | `P3` |
| **AUD-BE-28** | **P1 — Haute** | `workflow-steps` (`step2`) | `step2/mod.rs`, `step2/engine.rs` | Retour anticipé sur `send_error` sans lire `result_rx` ni joindre le thread `inference` ; invariant `stride == window - 2 * padding` non vérifié | Masquage complet de l'erreur réelle (CUDA OOM, etc.) ; décalage silencieux des numéros de frames | `P4` |
| **AUD-BE-30** | **P1 — Haute** | `workflow-steps` (`step3`) | `step3/cluster.rs`, `step3/mod.rs` | `ahc_labels` en `O(N³)` temps / `O(N²)` RAM ; `max_speakers` et `min_cluster_embeddings` ignorés | Latence et pic RAM (~450 Mo pour 1 h de parole) ; paramètres `config.toml` sans effet | `P4` |
| **AUD-BE-32** | **P1 — Haute** | `workflow-steps` (`step4`) | `step4/speaking.rs` | `split_csv_line` conserve les guillemets `"` ; clé `"mouthOpen"` absente de `ARKIT_52_BLENDSHAPE_NAMES` | CSV quotés rejetés en erreur bloquante ; composante `mouthOpen` toujours égale à `0.0` | `P3` |
| **AUD-BE-34** | **P1 — Haute** | `workflow-steps` (`step5`) | `step5/video.rs` | `write_output` sans `sync_all`/`fsutil::publish` (`.tmp` prévisible) ; divergence `FastObject`/`Value` (`id` strict, `audio: {}`) | Risque de `_tracking.json` tronqué sur coupure ; désérialisation en échec ou divergence métier | `P3` |
| **AUD-BE-38** | **P1 — Haute** | `workflow-steps` (`step7`) | `step7.rs` | Garde `ARCHIVES_DIR` tardive ; `delete_source` non conditionné à l'archivage ; `<stem>_ae.json` oublié dans `docs/` ; `details.copied` erroné ; `read_dir` non trié | Source supprimée malgré un archivage raté, `_ae.json` mal rangé, échecs masqués, manifeste non déterministe | `P4` |
| **AUD-BE-39** | **P1 — Haute** | `workflow-steps` (`step8`) | `step8.rs` | `spawn_progress_tail` relit tout le fichier toutes les 100 ms avec `HashSet` global ; race `CURRENT_CHILD_PID`/`exit(143)` ; `cleanup_drivers` compte `.jsx` et `.log` ensemble | Charge I/O croissante, perte de lignes répétées, enfants orphelins sur `SIGTERM`, rétention divisée par 2 | `P3` |
| **AUD-BE-42** | **P1 — Haute** | `workflow-steps` (`post`) | `post/a4.rs` | `split_csv_line` conserve les guillemets `"` et ne retire pas le BOM UTF-8 | CSV quotés rejetés silencieusement (`"CSV absent ou vide"`) | `P2` |
| **AUD-BE-43** | **P1 — Haute** | `workflow-steps` (`post`) | `post/a7.rs` | `pix_fmt_has_alpha` dupliqué/incomplet (`gbrap*`, `ayuv`), double `ffprobe`, `comp["work_area"]` non étendu sur `EndCard`, `comp["duration"]` basé sur `plan_tail` malgré `skipped`, `output["next_id"]` ignorant `max_item_id` | ProRes 4444 alpha rejeté à tort, end-card tronquée au rendu, durée de comp fausse, collision d'ID possible | `P2`, `P3` |
| **AUD-BE-44** | **P1 — Haute** | `workflow-steps` (`post`) | `post/overlay.rs` | `mov_source_window` ignore `start_time` sur `TailOverlay` ; `pix_fmt_has_alpha` dupliqué/incomplet (`gbrap*`, `ayuv`) | Fenêtre d'échantillonnage fausse sur `TailOverlay` (ex. `MOTION_FIN_EM6_V03.mov`) ; `.mov` `gbrap*` ignorés | `P4` |
| **AUD-BE-45** | **P1 — Haute** | `workflow-steps` (`post`) | `post/run.rs` | Repli `name.starts_with(stem)` dans `find_docs_file` ; audit de durée sur somme des segments ; panique worker sans `POST_DONE` | Association erronée (`Extrait 1` → `Extrait 10.csv`), faux avertissements sur chevauchement/trou, lot interrompu | `P4` |
| **AUD-BE-46** | **P1 — Haute** | `workflow-steps` (`post`) | `post/ecproj.rs` | `keys()`/`vec3()` exigent `vector.len() >= 3` ; `parent_info` retourne `null_parent: true` en dur ; seule `Scale` X (`value[0]`) est lue | Keyframes 2D `[x, y]` ignorées silencieusement (calque animé traité comme statique), géométrie/parenté fausses | `P3`, `P4` |
| **AUD-BE-51** | **P1 — Haute** | `workflow-steps` (`vision`) | `vision/ocr.rs` | `.take(DET_MAX_CANDIDATES)` *avant* filtrage `DET_MIN_SIZE` ; `target_width` CTC non borné ; repli CPU silencieux conservant `HardwareLock` | Perte de texte en bas d'image, pic RAM/latence sur boîte fine large, verrou matériel retenu inutilement | `P3` |
| **AUD-BE-08** | **P2 — Moyenne** | `workflow-core` | `mission.rs` (`extract_lot`, `decode_encoded_words`) | Sous-chaîne `"lot"` sans frontière de mot ; validation UTF-8 avant conversion `iso-8859-1` | Mauvais numéro de lot extrait (`"Pilote Ep 2 - Lot 136"` → `Some(2)`) ; octets Latin-1 `0x80..0xFF` perdus | `P1` |
| **AUD-BE-09** | **P2 — Moyenne** | `workflow-bridge` / `workflow-ingest` | `workflow-bridge/src/cuts.rs`, `workflow-ingest/src/email.rs` | `trimmed.split(',')` casse les timecodes à virgule ; `boundary=` sensible à la casse et `decode_base64` strict UTF-8 (Latin-1/Windows-1252) | Timecodes `"00:00:02,120"` coupés ; frontières `BOUNDARY=` ignorées ; base64 brut renvoyé | `P1`, `P2` |
| **AUD-BE-10** | **P2 — Moyenne** | `workflow-cli` | `src/main.rs` | `std::process::exit` court-circuite `Drop` et tronque modulo 256 ; `normalized_path` retombe sur le chemin brut | Connexions SQLite/guards `tracing` non fermés ; faux succès (`0`) possible ; `validate_retention_paths` affaibli | `P1` |
| **AUD-BE-11** | **P2 — Moyenne** | `workflow-core` / `workflow-ingest` | `lock.rs`, `config/config.toml`, `download.rs` | `HardwareLock` dans `/tmp` (risque `systemd-tmpfiles`/unlink) ; `sync_parent` synchrone dans `finalize_download` (`async`) | Rupture d'exclusion mutuelle GPU/TPU possible ; blocage d'un worker Tokio | `P1`, `P2` |
| **AUD-BE-12** | **P2 — Moyenne** | `workflow-cli` / Config / Script | `workflow-cli/src/main.rs`, `workflow-core/src/config.rs`, `scripts/start-rust.sh` | Monolithe CLI (~1 200 lignes, 6 tests triviaux) ; bornes non validées dans `validate_common` ; URL par défaut ignorant `WORKFLOW_SERVER_PORT` | Maintenabilité et couverture de tests faibles sur garde-fous destructifs ; config invalide acceptée | `P1` |
| **AUD-BE-15** | **P2 — Moyenne** | `workflow-ingest` | `url.rs` | `split_host_port` retire les crochets IPv6 sans les remettre dans `netloc` ; `decode_double_encoded` trop agressif sur `%3B` | URL IPv6 invalide (`http://::1:8080/...`) ; déséchappement indu de `%26` dans les valeurs de paramètres | `P2` |
| **AUD-BE-16** | **P2 — Moyenne** | `workflow-ingest` | `service.rs`, `history.rs`, `tracker.rs`, `webhook.rs` | SQLite synchrone sur Tokio (`execute`, `dry_run`), `used_fallback` erroné, `tracker.add` omet `fallback_url`, DST sur `NaiveDateTime`, `std::sync::Mutex` | Blocage Tokio, message de repli faux, doublon possible, cooldown faussé de ±1 h, risque d'empoisonnement de verrou | `P2` |
| **AUD-BE-19** | **P2 — Moyenne** | `workflow-server` | `http.rs`, `state.rs`, `progress.rs`, `runner.rs` | `POST /run_custom_sequence` accepte `[]` et doublons ; 18 `Regex` recompilées dans `ProgressParser::new` ; `rotate_log` suppose `.log` et garde 6 archives | Progression `current/total` faussée ; surcoût CPU inutile ; rotation décalée | `P2` |
| **AUD-BE-20** | **P2 — Moyenne** | Scripts / Ops | `scripts/switch-rust.sh` | Secrets dans `cmdline` (`curl -H`, `env`), fuite de processus/PID au timeout de `start`, `setsid` leader de groupe, `stop`/`kill` sans vérification d'identité ni gestion `set -e`, parsing TOML par `sed` | Fuite dans `/proc/<pid>/cmdline`, faux « déjà démarré », risque d'arrêt d'un PID recyclé | `P2` |
| **AUD-BE-22** | **P2 — Moyenne** | `workflow-schema` | `Cargo.toml`, `round_to` | Dépendance `thiserror` inutilisée ; allocation `String` + parsing à chaque appel de `round_to` | Dépendance morte ; surcoût si appelé en boucle par frame dans STEP3/4/5 | `P2` |
| **AUD-BE-27** | **P2 — Moyenne** | `workflow-steps` (`step1`) | `normalize.rs`, `mod.rs`, `sanitize.rs` | `resize_filter` sans préservation de ratio ; `HardwareLock` acquis trop tôt dans `run_step1` ; limite `255` en caractères au lieu d'octets UTF-8 | Vidéos 4:3/1:1/9:16 étirées, contention GPU/Coral inutile, échec `ENAMETOOLONG` sur noms accentués longs | `P3` |
| **AUD-BE-29** | **P2 — Moyenne** | `workflow-steps` (`step2`) | `windows.rs`, `mod.rs` | `write_scenes_csv` sans `sync_all`/`fsutil::publish` (`.csv.tmp`) ; avertissement obsolète vers `extract_archives.py --normalize-only` | Risque de CSV tronqué sur coupure ; référence à un script Python archivé | `P4` |
| **AUD-BE-31** | **P2 — Moyenne** | `workflow-steps` (`step3`) | `mod.rs` | `FPS = 25.0` codé en dur ; double `ffprobe` séquentiel + PCM16 entier en RAM ; log `<stem>.json` au lieu de `<stem>_audio.json` | Dérive face à STEP4 sur média non normalisé, pic RAM audio, log trompeur | `P4` |
| **AUD-BE-33** | **P2 — Moyenne** | `workflow-steps` (`step4`) | `mod.rs`, `json.rs`, `engine.rs`, `image.rs`, `tracking.rs` | `-r <fps>` forcé depuis `r_frame_rate` avec `stderr` jeté ; `total_frames_processed` écrit avant décodage sans `sync_parent` ; `TFLITE_INT8` non normalisé `[-1, 1]` ; panique dim nulle ; `Tracker::update` limité au 1er voisin | Désynchronisation STEP2/STEP3, erreurs FFmpeg masquées, saturation INT8, panique image vide, fragmentation d'IDs | `P3` |
| **AUD-BE-35** | **P2 — Moyenne** | `workflow-steps` (`step5`) | `batch.rs` | `keyword` testé sur le chemin complet (`matching_projects`) ; `Succès:` affiché malgré des erreurs dans `report.failures` | Sur-sélection si `work_dir` contient le mot-clé ; `ProgressParser` induit en erreur | `P3` |
| **AUD-BE-36** | **P2 — Moyenne** | `workflow-steps` (`step6`) | `step6.rs` | `parse_csv_segments` via `split(',')` sans guillemets/BOM ; `keyword` sur chemin complet ; faux `Succès:` ; erreurs masquées via `.ok()` dans `analyze_manifest_value` | Échec silencieux sur CSV quotés, sur-sélection de dossiers, faux succès dans les logs, manifeste invalide ignoré | `P4` |
| **AUD-BE-40** | **P2 — Moyenne** | `workflow-steps` (utilitaires) | `process.rs`, `template.rs`, `retention.rs` | `handle_signal` (SIGTERM PID seul + `_exit` immédiat) ; `template.rs` (chemins absolus + repli `format.duration` absent) ; `retention.rs` (`is_safe_root` non canonicalisé, `/media` et `/root` omis) | Enfants survivants au signal, `.ecproj` non portables, contournement possible de la garde racine | `P3` |
| **AUD-BE-47** | **P2 — Moyenne** | `workflow-steps` (`post`) | `post/a2.rs` | Auto-blocage `HardwareLock` sur échec partiel `Det`/`Rec` ; `Mutex` tenu pendant 12 `ffmpeg` ; matching sur phrases françaises ; `band_candidates` exécuté avant court-circuit | Repli CPU silencieux définitif, sérialisation inutile du décodage, fragilité de `triage_reviews`/`apply_emission_prior` | `P2` |
| **AUD-BE-48** | **P2 — Moyenne** | `workflow-steps` (`post`) | `post/detect.rs` | `cropdetect` ignore `output.status.success()` ; absence de `ChildGuard` ; division sans vérifier `specs.width > 0` | Échec `ffmpeg` masqué en `Ok(vec![])`, processus non enregistrés, risque de division par zéro | `P3` |
| **AUD-BE-49** | **P2 — Moyenne** | `workflow-steps` (`post`) | `post/a1.rs` | `duration` clampée à `[0.3, 4.0]` avec offset `start + 0.05` déborde au-delà de `segment.end` pour segment `< 0,35 s` | Analyse de frames appartenant au segment suivant | `P2` |
| **AUD-BE-52** | **P2 — Moyenne** | `workflow-steps` (`vision`) | `logo_detector.rs`, `source_logo.rs`, `dino.rs`, `frame.rs` | Clone de `self.input` par frame ; `alias_matches` supprime tiret/espace final (`"66merde.mp4"`) ; seuil `DinoEngine` figé à `0.50` ; panique `resize_bilinear` sur dim nulle | Allocation inutile, faux positifs d'alias, configuration probe figée, panique image vide | `P3` |
| **AUD-BE-53** | **P2 — Moyenne** | `workflow-steps` (`qa`) | `cache.rs`, `mod.rs`, `source_logo.rs`, `stage0.rs` | `fingerprint_from_export` ignore `mission_sidecar` ; hash de références inclut le chemin absolu ; `read_mask` ignore `options.ffmpeg`/`ffprobe` ; `parse_black_freeze` par index global ; `template_a6` (chutier / D-080) ; `check_mission` trop permissif ; double `ffprobe` | Cache obsolète ou invalidé à tort, binaires ignorés, faux positifs/négatifs Stage 0 | `P3` |

## 5. Audit détaillé par composant

### 5.1 Configuration, dépendances, CI & scripts

- **`AUD-BE-01` — Faux garde-fou `allow_remote`, exposition de `worker_token` et routes ouvertes** (`P0 — Critique` | `P1`, `P2`)
  - **Localisation** : `crates/workflow-core/src/config.rs` (`validate_server`, `ServerConfig::secret_key`), `crates/workflow-server/src/http.rs`, `assets/web/static/apiService.js`, `.agents/skills/frontend-timeline-designer/SKILL.md`.
  - **Analyse** :
    - `validate_server()` autorise l'écoute non-loopback (`allow_remote = true`) dès que `server.secret_key` est non vide et non préfixé `dev-`, en justifiant dans le commentaire que `GET /` injecte le `worker_token` dans la page HTML. Or `ServerConfig::secret_key` documente explicitement qu'« aucune session signée ne l'utilise encore côté Rust », `csrf_token()` est remplacé par une chaîne vide lors du rendu Minijinja, et `apiService.js` lit le jeton directement depuis `<meta name="worker-token">`.
    - `GET /` injecte donc `worker_token` en clair sans authentification avec une CSP autorisant `'unsafe-inline'`.
    - Les routes de lecture (`/status/*`, `/get_specific_log/*`, `/api/system_monitor`, `/api/csv_*`) ainsi que `POST /api/performance/frontend` ne passent pas par `authorize()`.
  - **Impact** : si l'application est exposée avec `allow_remote = true` sans proxy authentifiant externe (ou en cas de XSS), tout client obtient `X-Worker-Token` en clair et peut déclencher ou annuler toutes les étapes (`POST /run/*`, `POST /cancel/*`).
  - **Recommandation** : implémenter une vraie authentification (session signée via `secret_key` ou HTTP/Bearer avant de servir `GET /`), protéger les routes non publiques via `authorize()`, restreindre la CSP, ou retirer le faux sentiment de sécurité lié à `secret_key` en exigeant explicitement un reverse proxy authentifiant.

- **`AUD-BE-07` — Couplage au venv Python externe, `ort` en release candidate et absence de CI** (`P1 — Haute` | `P1`)
  - **Localisation** : `Cargo.toml`, `config/config.toml`, `AGENTS.md`.
  - **Analyse** : malgré l'archivage du dépôt Python legacy (D-086), la production charge encore `libonnxruntime.so.1.23.2` et les bibliothèques CUDA/cuDNN voisines depuis `/mnt/venv_ext4/transnet_cv5_env/lib/python3.11/site-packages/...` pour STEP2 et l'OCR A2 CUDA (hors `vendor/` et sans contrôle SHA-256). `Cargo.toml` épingle `ort = "=2.0.0-rc.10"` sur 4 briques critiques (STEP2, STEP3 ECAPA, Post OCR, QA). Aucune CI ne garantit `cargo fmt`, `cargo clippy -D warnings`, `cargo test` ni `cargo audit`.
  - **Recommandation** : figer les `.so` ONNX Runtime GPU + CUDA/cuDNN avec manifeste SHA-256 hors du venv Python, planifier la sortie de `2.0.0-rc.10` dès stabilisation, et ajouter un pipeline CI (ou hook pre-push) incluant `cargo audit`.

- **`AUD-BE-20` — Secrets en CLI et gestion fragile des processus dans `scripts/switch-rust.sh`** (`P2 — Moyenne` | `P2`)
  - **Exposition des secrets** : `ping_rust` passe `-H "X-Worker-Token: $TOKEN"` en argument à `curl`, et `check`/`start` passent `WORKFLOW_SERVER_WORKER_TOKEN` et `WORKFLOW_SERVER_SECRET_KEY` à la commande externe `env` (lisibles dans `/proc/<pid>/cmdline`). Utiliser des assignations shell directes et passer l'en-tête à `curl` via stdin (`curl -K - <<< "header = \"X-Worker-Token: $TOKEN\""`).
  - **Fuite au timeout de `start`** : si le serveur ne répond pas dans les 15 s (30 × 0,5 s), le script fait `exit 1` en laissant le processus tourner et `$PID_FILE` sur disque (l'appel suivant répondra à tort « déjà démarré »).
  - **Robustesse de `setsid` et `stop`** : si le script est déjà leader de groupe de processus, `setsid` forke et `$!` pointe sur le processus `setsid` déjà terminé. Côté `stop`, `is_running` ne vérifie pas l'identité du processus (risque de tuer un PID recyclé et son groupe avec `kill -9`), et `kill "$pid"` sous `set -e` avorte sans nettoyer `$PID_FILE` si le processus vient de s'arrêter.
  - **Parsing TOML fragile** : les `sed` dans `check` supposent des guillemets doubles sans commentaire de fin de ligne, alors que `workflow-server --check` valide déjà le TOML nativement.

### 5.2 `workflow-core`

- **`AUD-BE-02` — Paniques UTF-8 garanties dans `src/mission.rs`** (`P1 — Haute` | `P1`)
  - `html_to_text()` calcule `let lower = html.to_lowercase();` puis découpe `&lower[index..]` alors que `index` avance via `html[index..].chars().next()...len_utf8()`. De même, `split_video_filename()` calcule `end` sur `line.to_lowercase()` puis tranche `line[..end]` et `line[end..]`. Tout caractère changeant de longueur en octets à la mise en minuscules (`İ` U+0130 : 2 → 3 octets, `ẞ` U+1E9E : 3 → 2 octets, `K` U+212A : 3 → 1 octet) déclenche `byte index is not a char boundary` ou `index out of bounds` (bien que `parse_lenient_logos()` gère déjà le piège pour `İ`).
  - **Impact** : un seul email plante `workflow-cli` (STEP2–STEP8, `post run`, `email audit`), violant l'invariant documenté en tête de `mission.rs`.
  - **Recommandation** : remplacer `.to_lowercase()` par `.to_ascii_lowercase()` dans `html_to_text`, `split_video_filename` et `strip_video_extension`.

- **`AUD-BE-03` — Collision de fichiers temporaires en multi-thread (`src/fsutil.rs`)** (`P1 — Haute` | `P1`)
  - `hidden_temp_path` construit `.{name}.tmp.{pid}` à partir du seul `std::process::id()` et `write_atomic` ouvre via `File::create(&temp)` (qui tronque un fichier existant et suit les symlinks). Sous `post run` (`workers = 24`, `project_concurrency > 1`), `qa run --folder --workers 4` ou Axum, deux threads écrivant vers le même artefact s'écrasent ou échouent en `ENOENT` au `rename`.
  - **Recommandation** : ajouter un compteur monotone `AtomicU64` (`.{name}.tmp.{pid}.{seq}`, compatible avec `.*.tmp.*` de `purge_orphans`) et ouvrir via `OpenOptions::new().create_new(true).write(true)`.

- **`AUD-BE-05` — Fuite d'isolation (`email_proxy.db`), chemins relatifs cassants et effet de bord en validation** (`P1 — Haute` | `P1`)
  - **Localisation** : `src/isolation.rs`, `src/config.rs`, `workflow-cli/src/main.rs`, `config/config.toml`.
  - `validate_isolation()` contrôle `history_db`, `projects`, `archives`, `logs` et `downloads` sous `paths.base`, mais ignore `email_proxy.db` (`WORKFLOW_EMAIL_PROXY_DB`).
  - `config/config.toml` mélange chemins absolus (`/home/kidpixel/workflow-rs/...`) et relatifs (`paths.mission_overlays = "assets/mission_overlays"`, `steps.step8.panel_jsx`, `steps.step8.panel_config`). `validate_common()` appelle `overlays.is_dir()` relatif au `cwd`, faisant échouer `workflow-cli --config /home/kidpixel/workflow-rs/config/config.toml ...` lancé depuis `/tmp` (pratique pourtant documentée dans `AGENTS.md`).
  - `validate_isolation()` appelle `std::fs::create_dir_all` même lors de commandes lecture seule (`config check`, `config show`).
  - **Recommandation** : inclure `email_proxy.db` dans `ResolvedPaths` et `validate_isolation()`, résoudre les chemins relatifs par rapport à `server.workdir` (ou au parent du TOML), et rendre la validation pure sans `create_dir_all`.

- **`AUD-BE-08` — Faux positifs de `extract_lot` et décodage RFC 2047 ISO-8859-1 cassé (`src/mission.rs`)** (`P2 — Moyenne` | `P1`)
  - `extract_lot()` cherche `"lot"` sans frontière de mot et saute tout caractère non numérique jusqu'au premier chiffre (`"Pilote Ep 2 - Lot 136"` → `Some(2)` au lieu de `136` ; même risque avec `"complot"`, `"lotissement"`).
  - Dans `decode_encoded_words()`, `decode_quoted_printable_text` et `decode_base64_text` appellent `String::from_utf8(output).ok()` *avant* `charset.eq_ignore_ascii_case("iso-8859-1")` : tout octet Latin-1 accentué (`0x80..0xFF`, ex. `=E9`) échoue et n'est jamais décodé.
  - **Recommandation** : exiger une frontière de mot avant `"lot"` et restreindre les séparateurs à l'espacement/`#`/`_`/`-`/`:` ; retourner `Vec<u8>` depuis les décodeurs `Q`/`B` et convertir selon le `charset`.

- **`AUD-BE-11` — Emplacement de `HardwareLock` dans `/tmp` (et `sync_parent` bloquant dans `download.rs`)** (`P2 — Moyenne` | `P1`, `P2`)
  - Le verrou matériel par défaut `/tmp/workflow-rs-hw.lock` est exposé à `systemd-tmpfiles` ou à une suppression manuelle pendant qu'un processus tient `flock`, permettant à un second processus de recréer un nouvel inode et d'acquérir un verrou parallèle (rupture d'exclusion mutuelle GPU/TPU).
  - Dans `workflow-ingest/src/download.rs`, `finalize_download` (`async fn`) appelle `workflow_core::fsutil::sync_parent(target_path)` en synchrone sur un worker Tokio.
  - **Recommandation** : déplacer le verrou sous `runtime/` (ex. `runtime/workflow-rs-hw.lock`) ou `/run/user/$UID/`, et encapsuler `sync_parent` dans `tokio::task::spawn_blocking`.

### 5.3 `workflow-bridge`

- **`AUD-BE-09` (volet `cuts.rs`) — Découpe CSV cassant les timecodes à virgule** (`P2 — Moyenne` | `P1`)
  - `crates/workflow-bridge/src/cuts.rs` (`parse_segments`, `detect_start_line`) accepte `,` comme séparateur décimal dans `is_timecode_like` et `timecode_to_seconds`, mais découpe via `trimmed.split(',')` sans gérer les guillemets CSV — coupant `"00:00:02,120"` en deux colonnes.
  - **Recommandation** : réutiliser un découpage respectant les guillemets (comme `splitCsvLine` dans `MediaSolution.jsx`, mutualisé avec les autres parseurs CSV du dépôt).

### 5.4 `workflow-cli`

- **`AUD-BE-10` — `std::process::exit` court-circuitant `Drop` et durcissement de `validate_retention_paths`** (`P2 — Moyenne` | `P1`)
  - Les branches `Email::Import`, `Download`, `Step8`, `Post`, `Qa` appellent `std::process::exit(...)`, court-circuitant `Drop` sur les connexions SQLite et guards `tracing`. Dans `Step8`, `std::process::exit(outcome.exit_code)` peut tronquer modulo 256 (un multiple de 256 devient `0` = faux succès).
  - `normalized_path` retombe sur le chemin brut quand `std::fs::canonicalize` échoue (ex. chemin inexistant avec `..`), affaiblissant `starts_with` dans `validate_retention_paths`.
  - **Recommandation** : retourner `Result<ExitCode>` depuis `run()` (borner les échecs dans `1..=255` ou `ExitCode::FAILURE`) et normaliser lexicalement (ou canonicaliser le plus long ancêtre existant) dans `normalized_path`.

- **`AUD-BE-12` — Monolithe CLI sous-testé, bornes `validate_common` et port de `start-rust.sh`** (`P2 — Moyenne` | `P1`)
  - `crates/workflow-cli/src/main.rs` concentre ~1 200 lignes et seulement 6 tests unitaires triviaux (aucune couverture sur `validate_retention_paths`, `audit_missions`, `load_missions_for_folders`, `mission_folders_for_step8`).
  - `validate_common()` ne borne pas `a1_margin`/`a2_margin` (`NaN`, négatif ou nul), `steps.default_timeout_s` (`0`), `a2_ocr_threads` (`0`) ni `steps.step6.confidence_weight`.
  - Dans `scripts/start-rust.sh`, l'URL par défaut (`http://127.0.0.1:5019`) ignore un éventuel `WORKFLOW_SERVER_PORT` défini dans `config/launcher.env`.
  - **Recommandation** : découper en `commands/*.rs`, tester les garde-fous destructifs, valider les flottants (`is_finite()` et plages strictes), et dériver le port de `URL` dans `start-rust.sh`.

### 5.5 `workflow-schema`

- **`AUD-BE-22` — Dépendance morte et allocation dans `round_to`** (`P2 — Moyenne` | `P2`)
  - Dépendance `thiserror` inutilisée dans `Cargo.toml`.
  - `round_to` alloue une `String` et la re-parse à chaque appel (coût à surveiller en boucle par frame dans STEP3/4/5).

### 5.6 `workflow-tpu`

- **`AUD-BE-21` — Verrouillage PCIe, hygiène FFI `dlclose` et clone par inférence (`src/session.rs`)** (`P1 — Haute` | `P2`)
  - `Session::open` code `EDGETPU_APEX_PCI` en dur lors de `edgetpu_create_delegate`, ignorant `EDGETPU_APEX_USB` pourtant déclaré dans `ffi.rs` (blocage Coral USB ; ajouter un paramètre ou détecter via `edgetpu_list_devices`).
  - `Library::symbol<T: Copy>` fait un `transmute_copy` de `*mut c_void` vers `T` sans être marquée `unsafe fn`.
  - `Library::drop` appelle `dlclose` sur `libtensorflowlite_c.so` et `libedgetpu.so.1` à chaque destruction de `Session` (risque de crash C++ sur destructeurs statiques ou état USB/PCIe lors d'un rechargement ; mettre en cache via `OnceLock`).
  - `invoke()` exécute `let outputs = self.outputs.clone();` à chaque appel ; un emprunt destructuré (`let Self { tflite, outputs, output_specs, output_buffer, .. } = self;`) supprime cette allocation.

### 5.7 `workflow-ingest`

- **`AUD-BE-04` — Concurrence, reprise HTTP, plafond de taille et hygiène URL/nommage (`src/download.rs`)** (`P0 — Critique` | `P1`, `P2`)
  - **TOCTOU sur `.part`** : `resolve_filepath_conflicts` teste uniquement `!target_path.exists()` et ignore `.part`. Avec `max_concurrent > 1` (ex. `download.max_concurrent = 4`), deux téléchargements résolvant le même nom (`Content-Disposition`, repli timestamp) écrivent simultanément dans le même `.part`. Après 1 000 collisions, la boucle renvoie silencieusement `{stem}_1000{suffix}` et l'écrase.
  - **Absence de plafond d'octets** : `stream_to_part` n'impose aucune limite maximale, exposant `runtime/downloads` à un déni de service disque.
  - **Reprise HTTP cassée** : sur `ErrorKind::InvalidPayload` après reprise (`resumed_from > 0`), `download()` quitte la boucle sans retenter un téléchargement propre à zéro (un `.part` corrompu condamne la tentative). `stream_to_part` ne vérifie pas que `Content-Range` commence par `bytes {offset}-` sur une `206`, ni ne remet `effective_offset` à `0` si un proxy renvoie `200 OK` avec un en-tête `Content-Range`.
  - **Classification SSRF** : une redirection bloquée par le filtre anti-SSRF est classée `ErrorKind::Network` (réessayée `max_attempts` fois) au lieu de `ErrorKind::Auth`.
  - **URL & nommage** : `normalized.replace("dl=0", "dl=1")` modifie aveuglément toute URL (risque d'altérer une signature R2 ou `mdl=0`) ; `sanitize_filename` n'interdit ni `.` ni `..` (`Path::new("..").file_name()` retourne `None` et retombe sur `".."`).
  - **Recommandation** : réserver atomiquement destination et `.part` (registre en mémoire ou `create_new`), ajouter `max_download_bytes`, retomber à zéro sur `InvalidPayload` avec reprise, valider `Content-Range`, manipuler `dl=1` via `url::Url::query_pairs`, et rejeter `.`, `..` et les points de tête. *(Note : le `sync_parent` bloquant est suivi sous `AUD-BE-11`.)*

- **`AUD-BE-13` — Panique UTF-8 dans `decode_quoted_printable` (`src/email.rs`)** (`P0 — Critique` | `P2`)
  - `let hex = &input[index + 1..index + 3];` découpe une `&str` par index d'octets. Si un `=` précède un caractère ASCII suivi d'un caractère multi-octets (ex. `=aé`), `index + 3` tombe au milieu d'un point de code et panique. Décoder les nibbles directement depuis `bytes[index + 1]` et `bytes[index + 2]`.

- **`AUD-BE-06` — Rétention défaillante, `sync` bloquant, absence de SSRF/taille et cache TTL (`src/email.rs`, `workflow-cli/src/main.rs`)** (`P1 — Haute` | `P1`, `P2`)
  - `purge_retention()` appelle `self.list(10_000)` (`ORDER BY received_at DESC LIMIT 10000`) : au-delà de 10 000 missions, les plus anciennes ne sont plus retournées et la table grossit indéfiniment. De plus, `list()` charge tout en RAM (avec `body_text`), appelle `mission.parse_body()` et exécute N `DELETE` unitaires hors transaction.
  - `load_template_missions` (`store.list(1000)` STEP2–STEP7) et `load_missions_for_folders` (`store.list(2_000)` STEP8/`post` avec `a7_global_fallback = true`) relisent et re-parsent tous les corps à chaque étape.
  - `EmailProxyClient::sync()` interroge les détails séquentiellement : avec `index_limit = 50` et `timeout_s = 5`, un proxy dégradé peut bloquer STEP2 ou STEP8 pendant 250 s (ajouter coupe-circuit, ex. 3 timeouts consécutifs ou deadline globale 15 s).
  - `EmailProxyClient::new()` n'utilise ni `PublicOnlyResolver`, ni limite stricte de redirections (10 par défaut dans `reqwest`), ni plafond de taille sur `response.text().await`.
  - `EmailProxyClient::index()` met en cache TTL sans mémoriser `limit` : un appel `index(5)` suivi de `index(50)` dans la fenêtre TTL ne renvoie que 5 entrées.

- **`AUD-BE-14` — Sous-parties `multipart/*` imbriquées ignorées (`src/email.rs::extract_text`)** (`P1 — Haute` | `P2`)
  - En cas de `multipart/mixed` imbriquant un `multipart/alternative`, la boucle parente ne retient que les parties dont le `Content-Type` commence par `text/plain` ou `text/html` : le texte issu de la récursion est jeté (corps vide sur tout email avec pièces jointes).

- **`AUD-BE-09` (volet `email.rs`) — Paramètre `boundary=` et décodage base64 strict UTF-8** (`P2 — Moyenne` | `P1`, `P2`)
  - `strip_prefix("boundary=")` est sensible à la casse (non conforme RFC 2046 pour `BOUNDARY=` / `Boundary=`).
  - `decode_base64` utilise `String::from_utf8` strict et renvoie le base64 brut si l'email est encodé en Latin-1/Windows-1252.

- **`AUD-BE-15` — Normalisation URL IPv6 et `decode_double_encoded` (`src/url.rs`)** (`P2 — Moyenne` | `P2`)
  - `split_host_port` retire les crochets autour des IPv6 littérales (`[::1]`), mais `normalize_url` ne les remet jamais dans `netloc` (`http://::1:8080/...`).
  - `decode_double_encoded` applique `percent_decode_str` à toute l'URL dès qu'il voit `%3B`, risquant de déséchapper un `%26` légitime dans une valeur de paramètre.

- **`AUD-BE-16` — SQLite bloquant, `used_fallback`, `tracker`, DST et `std::sync::Mutex` (`service.rs`, `history.rs`, `tracker.rs`, `webhook.rs`)** (`P2 — Moyenne` | `P2`)
  - `IngestionService::execute()` et la branche `dry_run` de `check_once()` appellent `HistoryRepository` (`parking_lot::Mutex` + `busy_timeout = 30s`) en synchrone sur Tokio sans `spawn_blocking`.
  - Dans `execute()`, `used_fallback` est initialisé à `fallback_first` : si le repli échoue mais que l'URL R2 réussit ensuite, le message affiché indique encore le repli Dropbox.
  - `tracker.add()` n'enregistre que `plan.url` (pas `fallback_url`), laissant une fenêtre de doublon.
  - `cooldown_remaining_s` soustrait deux `NaiveDateTime` locaux (biais de ±1 h aux changements d'heure été/hiver ; passer en UTC RFC3339).
  - `service.rs`, `tracker.rs` et `webhook.rs` utilisent encore `std::sync::Mutex::lock().expect(...)` contrairement à `history.rs`/`email.rs` migrés sur `parking_lot`.

### 5.8 `workflow-server`

- **`AUD-BE-17` — Arrêt incomplet des groupes de processus et absence de garde RAII (`src/runner.rs`, `src/sequence.rs`)** (`P1 — Haute` | `P2`)
  - Les sous-processus sont lancés avec `process_group(0)`, mais sur timeout, dépassement de `terminating_at` ou erreur de `try_wait`, `execute_reserved` appelle `child.start_kill()` (seul le PID `workflow-cli`) au lieu de `terminate_pid_force(pid)` (`kill(-pid, SIGKILL)`). `ffmpeg` et `effectcraft-cli` peuvent survivre. Sur erreur `try_wait`, `log_writer.finish().await` est aussi sauté.
  - Contrairement à `FinishGuard` dans `runner.rs`, `run_sequence` n'a aucune garde RAII garantissant `complete_sequence` sur panique ou annulation : `sequence_running` resterait à `true` indéfiniment (`409 Conflict` sur toutes les actions).

- **`AUD-BE-18` — Appels bloquants `nvidia-smi` et SQLite synchrone (`src/http.rs`, `src/sequence.rs`)** (`P1 — Haute` | `P2`)
  - `gpu_metrics()` exécute `nvidia-smi` sans timeout ni cache TTL à chaque poll de `/api/system_monitor` : un driver NVIDIA figé peut saturer le pool `spawn_blocking`.
  - `csv_monitor_status` appelle `monitor_status_json()` (SQLite synchrone) directement sur le thread async Axum, et `db.record_sequence` est appelé en synchrone depuis `async fn run_sequence`.

- **`AUD-BE-19` — Validation de séquences personnalisées, regex et rotation de logs (`http.rs`, `state.rs`, `progress.rs`, `runner.rs`)** (`P2 — Moyenne` | `P2`)
  - `POST /run_custom_sequence` accepte `[]` ou des doublons (`["STEP5", "STEP5"]`) ; `finish_step` déduplique `sequence_completed` par `StepKey`, faussant `progress.current / progress.total`.
  - `ProgressParser::new` recompile 18 `Regex` à chaque lancement d'étape (à mutualiser via `OnceLock`).
  - `rotate_log` suppose l'extension `.log` (`with_extension`) et conserve 6 archives (`log.1`..`log.6`) pour une boucle `1..=5`.

*(Les constats de sécurité HTTP sur `GET /`, `worker_token`, CSP `'unsafe-inline'` et routes ouvertes sont consolidés dans `AUD-BE-01`.)*

### 5.9 `workflow-steps` — `step1` à `step8` et utilitaires

#### `step1` (extraction, normalisation, assainissement) — `P3`
- **`AUD-BE-23` (`P0 — Critique`)** — `normalize.rs::normalize_video` appelle `remove_if_exists(video_path)` *avant* `move_file(&temp_output_path, &final_destination)`. Si le renommage ou la copie échoue, la vidéo source et le temporaire sont définitivement perdus. Publier/renommer avant de supprimer l'original.
- **`AUD-BE-24` (`P0 — Critique`)** — `archive.rs` (`extract_zip`, `extract_tar`, `extract_rar`) journalise puis fait `continue` sur erreur de membre tout en retournant `Ok((_, true))` : tant qu'un autre fichier est extrait, l'archive est marquée traitée et supprimée si `delete_archive = true`.
- **`AUD-BE-25` (`P1 — Haute`)** — `normalize.rs::with_suffix` produit `<stem>.temp_normalize.mp4` sans extension source ni identifiant unique : sous `rayon` (`gpu_workers > 1`), `clip.avi` et `clip.mkv` écrivent dans le même temporaire. De plus, `normalize_video_with_fallback` déclenche un réencodage CPU complet même quand l'échec GPU provient d'une collision de nom (`clip.mp4` existant).
- **`AUD-BE-26` (`P1 — Haute`)** — `archive.rs` : `extract_tar` incrémente `security_issues` pour chaque dossier normal (`EntryType::Directory`). `ARCHIVE_EXTENSIONS` accepte `.7z` (non implémenté) mais exclut `.tar.gz`/`.tar.bz2`/`.tar.xz` (pourtant supportés). Dans `extract_rar`, `unrar` n'est pas tué (`child.kill()`) avant `wait_with_output()` en cas de `QuotaExceeded` (blocage sur bombe RAR).
- **`AUD-BE-27` (`P2 — Moyenne`)** — `resize_filter` impose `scale=1920:1080:flags=lanczos` sans préserver le ratio (déformation 4:3, 1:1, 9:16). `run_step1` (`mod.rs`) acquiert `HardwareLock` avant de vérifier s'il y a des archives et le garde pendant l'extraction CPU/disque. `sanitize.rs` borne `MAX_FILENAME_LENGTH = 255` en `.chars().count()` au lieu de **255 octets UTF-8** (risque `ENAMETOOLONG` sur ext4/XFS/tmpfs avec des noms français accentués).

#### `step2` (détection de scènes) — `P4`
- **`AUD-BE-28` (`P1 — Haute`)** — Dans `mod.rs::process_video`, si `TransNetEngine::infer` échoue et quitte après avoir envoyé l'erreur dans `result_tx`, `window_tx.send(...)` échoue sur canal fermé et retourne immédiatement `Err("le moteur d'inférence a arrêté la réception")` sans dépiler `result_rx` ni joindre le thread `inference` (cause réelle CUDA/OOM perdue). De plus, `validate_options` ne vérifie pas `options.stride == options.window - 2 * options.padding`, risquant un décalage silencieux des coupures de scène.
- **`AUD-BE-29` (`P2 — Moyenne`)** — `windows.rs::write_scenes_csv` écrit dans `path.with_extension("csv.tmp")` sans `sync_all` ni `workflow_core::fsutil::publish`. Dans `mod.rs::check_fps_conformance`, l'avertissement renvoie encore vers l'ancien script Python archivé `extract_archives.py --normalize-only`.
- *(Voir aussi **`AUD-BE-50`** pour `env::set_var("LD_LIBRARY_PATH", ...)`, duplication `preload_cuda_libraries`/`discover_nvidia_libs` et `ort::init_from` dans `step2/engine.rs`.)*

#### `step3` (diarisation / audio) — `P4`
- **`AUD-BE-30` (`P1 — Haute`)** — `cluster.rs::ahc_labels` alloue une matrice dense `N × N` en `f64` et scanne toutes les paires actives à chaque fusion (`O(N³)` temps / `O(N²)` RAM, ~450 Mo pour 1 h de parole) ; un algorithme *nearest-neighbor chain* donne le même linkage `average` en `O(N²)`. De plus, `max_speakers` (annoté `#[allow(dead_code)]`) et `min_cluster_embeddings` sont lus depuis `config.toml` mais ignorés.
- **`AUD-BE-31` (`P2 — Moyenne`)** — `mod.rs` : `write_audio_json` et `total_frames_for` codent `FPS = 25.0` en dur (dérive face à STEP4 sur média non normalisé) ; `extract_audio` exécute `ffprobe` deux fois (`has_audio_stream` + `probe_duration`) et accumule tout le PCM16 en mémoire via `wait_with_output()` ; le log de succès imprime `<stem>.json` au lieu de `<stem>_audio.json`.
- *(Voir aussi **`AUD-BE-50`** pour le `static ORT_INIT: OnceLock` indépendant dans `step3/ecapa.rs`.)*

#### `step4` (cascade Coral/CPU et suivi) — `P3`
- **`AUD-BE-32` (`P1 — Haute`)** — `speaking.rs::split_csv_line` conserve les guillemets `"` dans les valeurs (même bug que `post/a4.rs`). De plus, `SpeakingDetector::detect` cherche `"mouthOpen"` dans les blendshapes ARKit 52, clé absente de `ARKIT_52_BLENDSHAPE_NAMES` (`face.rs`), donc toujours égale à `0.0`.
- **`AUD-BE-33` (`P2 — Moyenne`)** —
  - `mod.rs::ffmpeg_command` force `-r <fps>` à partir de `r_frame_rate` (duplications/sauts sur VFR désynchronisant STEP4 de STEP2/STEP3) et redirige `stderr` vers `/dev/null`.
  - `json.rs::StreamingJson::create` écrit `total_frames_processed` *avant* le décodage (`null` ou inexact si `nb_frames` manque/diffère de `frame_index`) et `finish` ne synchronise pas le répertoire parent.
  - `engine.rs::encode_input` (`TFLITE_INT8`) calcule `(*value as f32 / scale + zero_point)` sur `0..255` sans normalisation `[-1, 1]` (contrairement à `TFLITE_FLOAT32` : si `scale ≈ 1/127.5`, tout > 2 sature à `127`).
  - `image.rs` (`resize_nearest`, `ResizeCache::new`) panique par underflow si `src.width == 0 || src.height == 0`.
  - `tracking.rs::Tracker::update` ne considère que l'unique objet suivi le plus proche : en cas de conflit, la seconde détection crée un nouvel ID `obj_N` au lieu de prendre le second plus proche.

#### `step5` (réduction JSON) — `P3`
- **`AUD-BE-34` (`P1 — Haute`)** — `video.rs::write_output` écrit dans `output.with_extension("tmp")` sans `sync_all` ni `fsutil::publish` (contrairement à `audio.rs` qui utilise `hidden_temp_path`, `sync_all` et `publish`). En outre, `FastFrame`/`FastObject` (quand `expression_summary == false`) exige des `String` stricts pour `id` et des nombres JSON natifs (là où `analytics.rs` tolère via `as_f64_loose`), et ne remet pas `active_speakers` à `[]` quand `speaking_sources.audio` vaut `{}` (contrairement à `process_tracked_object`).
- **`AUD-BE-35` (`P2 — Moyenne`)** — `batch.rs::matching_projects` teste `path.to_string_lossy().contains(keyword)` sur le chemin complet au lieu de `file_name()`. Et `Succès: réduction JSON terminée pour ...` est imprimé sur `stdout` même lorsque `report.failures` n'est pas vide (trompant `ProgressParser`).

#### `step6` (pré-traitement AE) — `P4`
- **`AUD-BE-36` (`P2 — Moyenne`)** — `parse_csv_segments` découpe via `split(',')` sans guillemets ni BOM UTF-8. `find_docs_dirs` teste `project.to_string_lossy().contains(keyword)` sur le chemin complet. `run_step6_batch` imprime `Succès: pré-traitement AE terminé pour ...` malgré des erreurs dans `report.failures`. Dans `analyze_manifest_value` (`load_index`), les erreurs de lecture ou JSON invalide sont converties silencieusement en index vide (`.ok()`).

#### `step7` (finalisation / archivage) — `P4`
- **`AUD-BE-37` (`P0 — Critique`)** — `finalize_project` appelle `fs::remove_dir_all(&output_project_dir)` *avant* `copy_tree(project_dir, &output_project_dir)`. Sur espace disque plein, erreur droits ou symlink interdit, l'ancienne sortie `/mnt/cache` est détruite et remplacée par un dossier partiel. Copier dans un dossier temporaire voisin avant renommage atomique.
- **`AUD-BE-38` (`P1 — Haute`)** —
  - La garde `starts_with(&options.archives_dir)` est vérifiée *après* l'archivage et la copie dans `output_project_dir`.
  - Un échec de `archive_project_analysis` ou de `write_output_synthetic_scenes` n'empêche pas `delete_source = true`.
  - `normalize_project_docs_structure` déplace `_audio.json`, `_tracking.json` et `<stem>.json` dans `docs/` mais oublie `<stem>_ae.json`.
  - `archive_project_analysis` renseigne `"audio": audio.is_some()` et `"tracking": tracking.is_some()` dans `details` au lieu de `audio_copied.is_some()` / `tracking_copied.is_some()`.
  - `find_projects_to_finalize` ne trie pas la sortie de `fs::read_dir` (manifeste STEP7 et ordre STEP8 non déterministes).

#### `step8`, `process.rs`, `template.rs`, `retention.rs` — `P3`
- **`AUD-BE-39` (`P1 — Haute`, `step8.rs`)** —
  - `spawn_progress_tail` appelle `fs::read(&path)` toutes les 100 ms (relecture intégrale depuis l'octet 0) et déduplique via un `HashSet<String>` global sans borne (supprimant les lignes légitimes répétées sur deux projets). Remplacer par un suivi d'offset sur `File`.
  - `install_signal_handler` présente une fenêtre de race autour de `CURRENT_CHILD_PID` : un `SIGTERM` reçu juste avant l'enregistrement du PID ou pendant la phase `post` appelle `std::process::exit(143)` sans tuer le sous-processus en cours.
  - `cleanup_drivers` compte conjointement `.jsx` et `.log` dans `max_drivers_kept` (ne conservant que `keep / 2` exécutions).
- **`AUD-BE-40` (`P2 — Moyenne`, utilitaires)** —
  - `process.rs::handle_signal` n'envoie `SIGTERM` qu'au PID direct (pas au groupe) puis appelle `_exit(128 + signal)` immédiatement sans attente ni escalade `SIGKILL`.
  - `template.rs::raw_project` injecte les chemins de la vidéo et de `sdm.png` tels quels (souvent absolus, contrairement aux chemins relatifs portables de `post/a7.rs`), et `probe` ne retombe pas sur `format.duration` si `stream.duration` manque.
  - `retention.rs::is_safe_root` compare `canonical` à `$HOME` et `cwd` non canonicalisés (contournable via symlink ou `/` final) et omet `/media` et `/root` des racines interdites de premier niveau.

### 5.10 `workflow-steps` — `post`

- **`AUD-BE-41` — Deadlock `stdout`/`stderr` dans `post/overlay.rs::sample_mov_bounds`** (`P0 — Critique` | `P4`)
  - `child.stderr` n'est lu qu'après `child.wait()`, contrairement à `detect.rs` qui le draine dans un thread dédié : un `ffmpeg` remplissant le tampon de 64 Kio sur un `.mov` bruité/corrompu bloque définitivement. Le processus n'est pas non plus enregistré dans `process::ChildGuard`.

- **`AUD-BE-42` — Parsing CSV quoté et BOM dans `post/a4.rs::split_csv_line`** (`P1 — Haute` | `P2`)
  - Le `match` sur `'"'` bascule `quoted = !quoted` sans `continue`, conservant les guillemets dans `current` (un en-tête `"Frame In"` échoue silencieusement la recherche de colonnes et le parsing `f64`). Retrait du BOM UTF-8 (`\u{feff}`) également absent.

- **`AUD-BE-43` — Alpha, double `ffprobe`, `work_area`, `plan_tail` et `next_id` dans `post/a7.rs`** (`P1 — Haute` | `P2`, `P3`)
  - *(Volet `P2`)* `pix_fmt_has_alpha` est dupliqué localement sans `gbrap`, `ayuv` ni normalisation casse/espaces (un ProRes 4444 en `gbrap10le` est accepté en STEP1–4 puis rejeté par A7). `probe_mov` lance deux `ffprobe` séquentiels (vidéo puis `audio_stream_present`) au lieu d'une seule sonde sans `-select_streams`.
  - *(Volet `P3`)* Lors d'un `EndCard`, `comp["duration"]` est étendu sans mettre à jour `comp["work_area"]` (risque de troncature au rendu). Si l'end-card est ignorée (`skipped`) mais qu'un autre PNG est inséré, `comp["duration"]` ajoute quand même `plan_tail(additions)` (alors que `outcome.tail_s` vaut `0.0`). Enfin, `output["next_id"]` ignore `max_item_id`.

- **`AUD-BE-44` — Fenêtre source `TailOverlay` et `pix_fmt_has_alpha` dans `post/overlay.rs`** (`P1 — Haute` | `P4`)
  - `mov_source_window` ignore `start_time` du calque : pour un `TailOverlay` de 12 s démarrant à `t = 8 s` (`start_time = 8 s`, `in_point = 8 s`), il échantillonne `8..12 s` au lieu de `0..12 s` (ex. `MOTION_FIN_EM6_V03.mov`).
  - Même duplication incomplète de `pix_fmt_has_alpha` que `a7.rs` (manque `gbrap`, `ayuv`, normalisation casse/espaces).

- **`AUD-BE-45` — Appariement préfixe, audit de durée et résilience worker dans `post/run.rs`** (`P1 — Haute` | `P4`)
  - Dans `find_docs_file`, le repli `name.starts_with(stem)` associe `Extrait 10.csv` ou `Extrait 10_ae.json` au projet `Extrait 1` lorsque ses fichiers manquent.
  - `audit_checks` / `append_mission_checks` comparent `segments.iter().map(Segment::duration).sum() + tail_s` à `meta.duration`, générant de faux avertissements sur chevauchement ou trou (alors qu'A7 utilise `main_s = max(segment.end)`).
  - Dans `run_post_jobs_with_runtime`, une panique dans un worker interrompt le lot entier sans émettre `POST_DONE`.

- **`AUD-BE-46` — Keyframes 2D, `null_parent` et `Scale` dans `post/ecproj.rs`** (`P1 — Haute` | `P3`, `P4`)
  - `keys()` et `vec3()` exigent `vector.len() >= 3` : les propriétés ou keyframes 2D (`[x, y]`) sont ignorées silencieusement (A1/A2/A6 traitent un calque animé comme statique).
  - Dans `parent_info`, si le parent n'a pas de groupe `Transform`, la fonction retourne `null_parent: true` en dur au lieu de la variable `null_parent`.
  - Dans `segments`, seule la composante X de `Scale` (`value[0]`) est lue et utilisée pour la projection Y.

- **`AUD-BE-47` — Verrouillage `HardwareLock`, `Mutex` et phrases françaises dans `post/a2.rs`** (`P2 — Moyenne` | `P2`)
  - Dans `A2OcrRuntime::engines()`, si `HardwareLock::acquire` et `DetEngine::load_with` réussissent mais que `RecEngine::load_with` échoue, `self.lock` reste stocké : l'appel suivant retente `HardwareLock::acquire(..., false)` sur le verrou déjà détenu, échoue et bascule définitivement sur CPU.
  - `collect_ocr_evidence` verrouille `Mutex<A2OcrRuntime>` *avant* l'extraction des 12 frames `ffmpeg`, bloquant les autres appelants pendant le décodage.
  - `triage_reviews` et `apply_emission_prior` matchent des sous-chaînes françaises (`reason.starts_with("bande basse sombre (")`, `reason.contains("texte persistant confirmé")`) : utiliser un `reason_code` structuré dans `details`.
  - Sur segments keyframés ou échelles hétérogènes, `decide_a2` exécute le scan coûteux `band_candidates` avant le court-circuit de `decide_impl`.

- **`AUD-BE-48` — Contrôle d'erreur, `ChildGuard` et division dans `post/detect.rs`** (`P2 — Moyenne` | `P3`)
  - `cropdetect` ne vérifie pas `output.status.success()` (un échec `ffmpeg` renvoie `Ok(vec![])`).
  - `band_candidates_with_options` et `native_letterbox` n'enregistrent pas `ffmpeg` dans `process::ChildGuard` et ne vérifient pas `specs.width > 0` avant division.

- **`AUD-BE-49` — Débordement de fenêtre sur segments courts dans `post/a1.rs`** (`P2 — Moyenne` | `P2`)
  - Pour un segment `< 0,35 s`, `duration = (segment.duration() - 0.1).clamp(0.3, 4.0)` combiné à `segment.start + 0.05` déborde au-delà de `segment.end` et analyse des frames du segment suivant.

*(Voir aussi **`AUD-BE-50`** pour `post/logo.rs::LogoAnnotation::new`, qui appelle `init_ort` sans `init_ort_with_cuda` alors que le périphérique par défaut est `ExecutionDevice::Cuda`.)*

### 5.11 `workflow-steps` — `vision` & initialisation ORT/CUDA transverse

- **`AUD-BE-50` — UB POSIX `LD_LIBRARY_PATH` à chaud et fragmentation ORT/CUDA** (`P0 — Critique` | `P3`, `P4`)
  - **Localisation** : `vision/inference.rs`, `step2/engine.rs`, `step3/ecapa.rs`, `vision/logo_detector.rs`, `post/logo.rs`.
  - **Analyse** :
    - `configure_library_paths` appelle `std::env::set_var("LD_LIBRARY_PATH", ...)` à chaud en contexte multithread (**UB POSIX** avec Rayon / threads QA / Post) dans `vision/inference.rs` et `step2/engine.rs`.
    - `preload_cuda_libraries` et `discover_nvidia_libs` sont dupliqués entre `vision/inference.rs` et `step2/engine.rs`, exécutés sans `OnceLock` (fuites de handles `Library` via `std::mem::forget`).
    - L'initialisation ONNX Runtime est fragmentée (`ORT_INIT` distinct dans `vision/inference.rs` et `step3/ecapa.rs`, `ort::init_from` non protégé par `OnceLock` partagé dans `step2/engine.rs`), et un unique `ORT_INIT` ignore un changement ultérieur du chemin `onnxruntime`.
    - `vision/logo_detector.rs` et `post/logo.rs` appellent `init_ort` au lieu de `init_ort_with_cuda` (pas de préchargement CUDA autonome).
  - **Recommandation** : supprimer tout `env::set_var` multithread ; centraliser un unique `OnceLock` ORT et le préchargement CUDA via `dlopen` partagé par les 5 sites.

- **`AUD-BE-51` — Filtrage OCR, largeur CTC non bornée et repli CPU (`vision/ocr.rs`)** (`P1 — Haute` | `P3`)
  - `DetEngine::detect` tronque à `DET_MAX_CANDIDATES` (`1000`) *avant* d'écarter les composantes `< DET_MIN_SIZE` (le bruit fin en haut d'image évince du texte réel).
  - `RecEngine::recognize` ne borne pas `target_width` (allocations/latence excessives sur boîtes très larges et fines).
  - `build_session` bascule silencieusement sur CPU quand CUDA échoue, laissant `A2OcrRuntime` conserver le `HardwareLock`.

- **`AUD-BE-52` — Clone, alias, seuil figé et image vide (`vision/{logo_detector,source_logo,dino,frame}.rs`)** (`P2 — Moyenne` | `P3`)
  - `logo_detector.rs` clone le tampon `self.input` à chaque frame dans `detect()` *(voir aussi `AUD-BE-50` pour `init_ort`)*.
  - `source_logo.rs::alias_matches` supprime le tiret final et les espaces des alias préfixes (`"66M -"` → `"66m"`), matchant sans séparateur (`"66merde.mp4"`), à l'inverse de `a1::is_66_minutes`.
  - `dino.rs::DinoEngine::load` interdit de modifier `threshold` dans le JSON du probe (`(probe.threshold - 0.50).abs() < 1e-6`).
  - `frame.rs::resize_bilinear` panique si l'image source a une dimension nulle.

### 5.12 `workflow-steps` — `qa`

- **`AUD-BE-53` — Cache, binaires configurés et contrôles Stage 0 (`qa/{cache,mod,source_logo,stage0}.rs`)** (`P2 — Moyenne` | `P3`)
  - `cache.rs` / `mod.rs` : `fingerprint_from_export` ignore `options.mission_sidecar` et le sidecar du dossier vidéo (modifier un sidecar explicite n'invalide pas le cache) ; `source_logo_references_hash` inclut le chemin absolu des fichiers (déplacer le dossier invalide tout le cache).
  - `source_logo.rs::run` appelle `overlay::read_mask(project)` au lieu de `read_mask_with(project, &options.ffmpeg, &options.ffprobe)`, ignorant les binaires configurés.
  - `stage0.rs` :
    - `parse_black_freeze` appareille `starts`, `ends` et `durations` par index global au lieu d'un parcours séquentiel par ligne.
    - `template_a6` vérifie `sdm.png` dans le chutier (`items`) au lieu des calques actifs de la composition et ignore le déclenchement par mission (D-080).
    - `check_mission` retourne `Pass` dès que tous les `missing` sont `known_absent`, sans contrôler d'autres `reasons` ni la présence réelle des calques `added` dans le `.ecproj`.
    - `probe_specs` lance deux processus `ffprobe` séparés au lieu d'un seul.

## 6. Constats transverses (actions à mutualiser)

| Motif transverse | Sites impactés | IDs liés | Action unifiée recommandée |
| --- | --- | --- | --- |
| **UB `LD_LIBRARY_PATH` & ORT/CUDA dupliqué** | `vision/inference.rs`, `step2/engine.rs`, `step3/ecapa.rs`, `vision/logo_detector.rs`, `post/logo.rs` | `AUD-BE-50`, `AUD-BE-52` | Un seul helper d'init ORT/CUDA (`OnceLock` + `dlopen`, zéro `env::set_var` multithread) |
| **Parseurs CSV ad hoc (guillemets / BOM)** | `workflow-bridge/src/cuts.rs`, `post/a4.rs`, `step4/speaking.rs`, `step6.rs` | `AUD-BE-09`, `AUD-BE-32`, `AUD-BE-36`, `AUD-BE-42` | Extraire un unique helper CSV conforme RFC 4180 + retrait du BOM UTF-8 (`\u{feff}`) |
| **`pix_fmt_has_alpha` dupliqué et incomplet** | `post/a7.rs`, `post/overlay.rs` | `AUD-BE-43`, `AUD-BE-44` | Déléguer exclusivement à `crate::media::pix_fmt_has_alpha` (`gbrap*`, `ayuv`, casse/espaces) |
| **Durabilité des écritures disque** | `fsutil.rs`, `step2/windows.rs`, `step5/video.rs`, `step4/json.rs` | `AUD-BE-03`, `AUD-BE-29`, `AUD-BE-33`, `AUD-BE-34` | `AtomicU64` + `create_new` dans `fsutil`, puis `hidden_temp_path` + `sync_all` + `fsutil::publish` partout |
| **Cycle de vie processus & `ChildGuard`** | `workflow-server/runner.rs` & `sequence.rs`, `step8.rs`, `process.rs`, `step2/mod.rs`, `post/overlay.rs`, `post/detect.rs` | `AUD-BE-17`, `AUD-BE-28`, `AUD-BE-39`, `AUD-BE-40`, `AUD-BE-41`, `AUD-BE-48` | Tuer le groupe (`terminate_pid_force`), drainer `stderr` en thread dédié, enregistrer tous les `ffmpeg` longs dans `ChildGuard`, généraliser RAII |
| **SQLite / I/O synchrones sur runtime async** | `workflow-ingest/{service,download}.rs`, `workflow-server/{http,sequence}.rs` | `AUD-BE-11`, `AUD-BE-16`, `AUD-BE-18` | Déporter dans `tokio::task::spawn_blocking` et ajouter timeout + cache TTL sur `nvidia-smi` |
| **Double `ffprobe` séquentiel** | `post/a7.rs`, `qa/stage0.rs`, `step3/mod.rs` | `AUD-BE-31`, `AUD-BE-43`, `AUD-BE-53` | Mutualiser une sonde unique sans `-select_streams` |
| **`keyword` sur chemin complet & faux `Succès:`** | `step5/batch.rs`, `step6.rs` | `AUD-BE-35`, `AUD-BE-36` | Filtrer sur `file_name()` et n'émettre `Succès:` que si `report.failures.is_empty()` |

## 7. Plan de remédiation consolidé et priorisé

### P0 — Critique (sécurité, intégrité des données, UB, deadlocks)

- [ ] **AUD-BE-01** — Implémenter une vraie authentification avant `GET /` (ou retirer le faux garde-fou `secret_key` et exiger un reverse proxy authentifiant), protéger les routes ouvertes via `authorize()` et resserrer la CSP (`'unsafe-inline'`).
- [ ] **AUD-BE-04** — Rendre la réservation destination/`.part` atomique (`max_concurrent > 1`), ajouter `max_download_bytes`, retenter à zéro sur `InvalidPayload` avec reprise, valider `Content-Range`, classer le blocage SSRF en `Auth`, réécrire `dl=1` via `url::Url::query_pairs`, et rejeter `.`, `..` et les points de tête dans `sanitize_filename`.
- [ ] **AUD-BE-13** — Corriger le slicing UTF-8 de `workflow-ingest/src/email.rs::decode_quoted_printable` en lisant directement les octets.
- [ ] **AUD-BE-23** — Dans `step1/normalize.rs`, déplacer `temp_output_path` vers `final_destination` *avant* de supprimer `video_path`.
- [ ] **AUD-BE-24** — Dans `step1/archive.rs`, échouer l'archive dès qu'un membre échoue (ne jamais marquer traitée ni supprimer une archive incomplète).
- [ ] **AUD-BE-37** — Dans `step7.rs`, copier vers un dossier temporaire voisin avant de remplacer atomiquement `output_project_dir`.
- [ ] **AUD-BE-41** — Dans `post/overlay.rs::sample_mov_bounds`, drainer `stderr` dans un thread dédié et enregistrer `ffmpeg` dans `ChildGuard`.
- [ ] **AUD-BE-50** — Supprimer tout `env::set_var("LD_LIBRARY_PATH", ...)` multithread et centraliser un unique `OnceLock` ORT + préchargement CUDA via `dlopen` entre `vision/inference.rs`, `step2/engine.rs`, `step3/ecapa.rs`, `vision/logo_detector.rs` et `post/logo.rs`.

### P1 — Haute (fiabilité opérationnelle, processus, exactitude métier, supply chain)

- [ ] **AUD-BE-02** — Remplacer `.to_lowercase()` par `.to_ascii_lowercase()` dans `mission.rs` (`html_to_text`, `split_video_filename`, `strip_video_extension`).
- [ ] **AUD-BE-03** — Ajouter un compteur `AtomicU64` à `hidden_temp_path` et ouvrir via `OpenOptions::create_new(true)` dans `fsutil.rs`.
- [ ] **AUD-BE-05** — Intégrer `email_proxy.db` à `ResolvedPaths`/`validate_isolation()`, résoudre les chemins relatifs de `config.toml` par rapport à `server.workdir` (ou parent TOML) et supprimer `create_dir_all` en validation.
- [ ] **AUD-BE-06** — Réécrire `purge_retention` en SQL transactionnel sans `LIMIT` ni `parse_body()`, durcir `EmailProxyClient` (SSRF, redirections, plafond de taille, coupe-circuit), réduire les relectures répétées et inclure `limit` dans la clé de cache TTL d'`index()`.
- [ ] **AUD-BE-07** — Figer les `.so` ONNX Runtime/CUDA/cuDNN hors du venv Python avec manifeste SHA-256, planifier la sortie d'`ort = "=2.0.0-rc.10"` et ajouter une CI (`fmt`, `clippy -D warnings`, `test`, `audit`).
- [ ] **AUD-BE-14** — Conserver le résultat récursif des sous-parties `multipart/*` imbriquées dans `email.rs::extract_text`.
- [ ] **AUD-BE-17** — Remplacer `child.start_kill()` par `terminate_pid_force(pid)` (+ `log_writer.finish()` sur erreur `try_wait`) dans `runner.rs` et ajouter une garde RAII dans `sequence.rs`.
- [ ] **AUD-BE-18** — Ajouter timeout + cache TTL sur `nvidia-smi` et déporter `csv_monitor_status` / `db.record_sequence` dans `spawn_blocking`.
- [ ] **AUD-BE-21** — Exposer/détecter PCIe vs USB dans `workflow-tpu/src/session.rs`, marquer `Library::symbol` `unsafe`, mettre la bibliothèque en cache `OnceLock` (éviter `dlclose`) et supprimer le clone de `self.outputs`.
- [ ] **AUD-BE-25** — Rendre le temporaire de `step1/normalize.rs` unique par extension/ID et ne pas rebasculer sur CPU en cas de collision de nom.
- [ ] **AUD-BE-26** — Exclure les dossiers TAR de `security_issues`, aligner `ARCHIVE_EXTENSIONS` (`.7z`, `.tar.gz`/`.bz2`/`.xz`) et tuer `unrar` avant `wait` sur `QuotaExceeded`.
- [ ] **AUD-BE-28** — Dans `step2/mod.rs`, dépiler `result_rx` et joindre le thread `inference` sur erreur, et vérifier `stride == window - 2 * padding`.
- [ ] **AUD-BE-30** — Passer `step3/cluster.rs::ahc_labels` en *nearest-neighbor chain* `O(N²)` et brancher (ou retirer) `max_speakers`/`min_cluster_embeddings`.
- [ ] **AUD-BE-32** — Corriger `step4/speaking.rs::split_csv_line` (helper CSV partagé) et corriger/remplacer la clé `"mouthOpen"` absente d'`ARKIT_52_BLENDSHAPE_NAMES`.
- [ ] **AUD-BE-34** — Migrer `step5/video.rs::write_output` vers `hidden_temp_path` + `sync_all` + `fsutil::publish` et unifier `FastObject`/`Value`.
- [ ] **AUD-BE-38** — Déplacer la garde `ARCHIVES_DIR` en tête de `finalize_project`, bloquer `delete_source` si l'archivage échoue, déplacer `<stem>_ae.json` dans `docs/`, corriger `details.copied` et trier `find_projects_to_finalize`.
- [ ] **AUD-BE-39** — Remplacer `fs::read` + `HashSet` global dans `step8.rs::spawn_progress_tail` par un suivi d'offset sur `File`, sécuriser `install_signal_handler` (sans `exit(143)` hors groupe) et séparer `.jsx`/`.log` dans `cleanup_drivers`.
- [ ] **AUD-BE-42** — Remplacer `post/a4.rs::split_csv_line` par le helper CSV partagé (guillemets + BOM UTF-8).
- [ ] **AUD-BE-43** — Dans `post/a7.rs`, déléguer `pix_fmt_has_alpha` à `crate::media::pix_fmt_has_alpha`, unifier `ffprobe`, mettre à jour `comp["work_area"]` sur `EndCard`, calculer `tail` sur les calques effectivement insérés et tenir compte de `max_item_id` dans `next_id`.
- [ ] **AUD-BE-44** — Dans `post/overlay.rs`, corriger `mov_source_window` avec `start_time` et déléguer `pix_fmt_has_alpha` à `crate::media::pix_fmt_has_alpha`.
- [ ] **AUD-BE-45** — Supprimer le repli `starts_with(stem)` dans `post/run.rs::find_docs_file`, aligner l'audit de durée sur `max(segment.end)` et garantir `POST_DONE` même en cas de panique worker.
- [ ] **AUD-BE-46** — Supprimer l'exigence `vector.len() >= 3` pour keyframes/propriétés 2D, corriger `null_parent: true` en dur et prendre en compte `Scale` Y dans `post/ecproj.rs`.
- [ ] **AUD-BE-51** — Dans `vision/ocr.rs`, filtrer `DET_MIN_SIZE` avant `.take(DET_MAX_CANDIDATES)`, borner `target_width` CTC et libérer `HardwareLock` en cas de repli CPU.

### P2 — Moyenne (qualité métier, durabilité mineure, performances, outillage)

- [ ] **AUD-BE-08** — Ajouter une frontière de mot / séparateurs stricts dans `extract_lot` et retourner `Vec<u8>` avant conversion `iso-8859-1` dans `decode_encoded_words`.
- [ ] **AUD-BE-09** — Utiliser le helper CSV partagé dans `workflow-bridge/src/cuts.rs`, parser `boundary=` sans casse et tolérer les charsets non-UTF-8 dans `decode_base64` (`email.rs`).
- [ ] **AUD-BE-10** — Retourner `Result<ExitCode>` depuis `workflow-cli::run()` (fini `std::process::exit`) et implémenter une normalisation lexicale / ancêtre existant dans `normalized_path`.
- [ ] **AUD-BE-11** — Déplacer `HardwareLock` hors de `/tmp` (`runtime/` ou `/run/user/$UID/`) et encapsuler `sync_parent` de `download.rs` dans `spawn_blocking`.
- [ ] **AUD-BE-12** — Découper `workflow-cli` en `commands/*.rs`, tester les garde-fous destructifs, borner `validate_common` (`is_finite()` / plages) et dériver le port de `URL` dans `scripts/start-rust.sh`.
- [ ] **AUD-BE-15** — Remettre les crochets IPv6 dans `url.rs::normalize_url` et cibler `decode_double_encoded` sans casser `%26`.
- [ ] **AUD-BE-16** — Déporter SQLite dans `spawn_blocking` (`service.rs`), corriger `used_fallback`, enregistrer `fallback_url` dans `tracker.add()`, passer `cooldown_remaining_s` en UTC RFC3339 et migrer vers `parking_lot::Mutex` (`service.rs`, `tracker.rs`, `webhook.rs`).
- [ ] **AUD-BE-19** — Refuser liste vide/doublons dans `POST /run_custom_sequence`, mutualiser les 18 `Regex` via `OnceLock` et corriger `rotate_log`.
- [ ] **AUD-BE-20** — Dans `scripts/switch-rust.sh`, masquer les secrets (`curl -K -`, assignations shell sans `env`), nettoyer le PID sur timeout de `start`, sécuriser `setsid`/`stop` et s'appuyer sur `workflow-server --check`.
- [ ] **AUD-BE-22** — Retirer `thiserror` inutilisée et éviter l'allocation `String` dans `workflow-schema::round_to`.
- [ ] **AUD-BE-27** — Préserver le ratio d'aspect dans `resize_filter`, retarder `HardwareLock` dans `step1/mod.rs` et borner `sanitize.rs` à 255 **octets** UTF-8.
- [ ] **AUD-BE-29** — Migrer `step2/windows.rs::write_scenes_csv` vers `fsutil::publish` et actualiser le message `check_fps_conformance`.
- [ ] **AUD-BE-31** — Utiliser le FPS réel, fusionner les deux `ffprobe`, diffuser le PCM sans tout garder en RAM et corriger le nom loggé `<stem>_audio.json` dans `step3/mod.rs`.
- [ ] **AUD-BE-33** — Fiabiliser `-r`/FPS et capturer `stderr` (`step4/mod.rs`), écrire `total_frames_processed` en fin + `sync_parent` (`json.rs`), vérifier la quantification `TFLITE_INT8` (`engine.rs`), garder les dimensions nulles (`image.rs`) et améliorer l'affectation du `Tracker`.
- [ ] **AUD-BE-35** — Filtrer `keyword` sur `file_name()` et conditionner `Succès:` à l'absence d'erreurs dans `step5/batch.rs`.
- [ ] **AUD-BE-36** — Utiliser le helper CSV partagé, filtrer `keyword` sur `file_name()`, conditionner `Succès:` et journaliser/remonter les erreurs d'`analyze_manifest_value` dans `step6.rs`.
- [ ] **AUD-BE-40** — Tuer le groupe avec escalade `SIGKILL` dans `process.rs::handle_signal`, utiliser des chemins relatifs + repli `format.duration` dans `template.rs`, et canonicaliser `$HOME`/`cwd` + ajouter `/media` et `/root` dans `retention.rs`.
- [ ] **AUD-BE-47** — Libérer `self.lock` si `RecEngine::load_with` échoue, ne prendre `Mutex<A2OcrRuntime>` qu'après décodage `ffmpeg`, utiliser un `reason_code` structuré et court-circuiter avant `band_candidates` dans `post/a2.rs`.
- [ ] **AUD-BE-48** — Vérifier `output.status.success()` dans `cropdetect`, enregistrer `ffmpeg` dans `ChildGuard` et vérifier `specs.width > 0` dans `post/detect.rs`.
- [ ] **AUD-BE-49** — Borner la fenêtre d'analyse de `post/a1.rs` à `segment.end` pour les segments `< 0,35 s`.
- [ ] **AUD-BE-52** — Éviter le clone de `self.input` (`logo_detector.rs`), préserver le séparateur d'alias (`source_logo.rs`), assouplir `threshold` (`dino.rs`) et garder les dimensions nulles dans `resize_bilinear` (`frame.rs`).
- [ ] **AUD-BE-53** — Intégrer `mission_sidecar` et retirer le chemin absolu du hash (`qa/cache.rs`), passer `options.ffmpeg`/`ffprobe` (`qa/source_logo.rs`), et corriger `parse_black_freeze`, `template_a6`, `check_mission` et le double `ffprobe` (`qa/stage0.rs`).

## 8. Annexe — Journal de fusion et arbitrages de sévérité

| Sujet / Constat | Statut d'origine par partie | Décision retenue | Justification |
| --- | --- | --- | --- |
| `allow_remote` / `worker_token` (`AUD-BE-01`) | `P1` : **P0** ; `P2` : **Haute** (`http.rs`) | **P0 — Critique** | Sévérité la plus élevée retenue ; fusion `config.rs`/`apiService.js` + CSP `'unsafe-inline'` et routes ouvertes `http.rs`. |
| TOCTOU `.part` `download.rs` (`AUD-BE-04`) | `P1` : **P1** ; `P2` : **Critique** | **P0 — Critique** | Sévérité la plus élevée retenue (corruption silencieuse d'archives en concurrence). Tous les détails `P1` et `P2` sont conservés. |
| `email.rs` — `decode_quoted_printable`, `extract_text`, `boundary=`, `purge_retention` | `P1` : **P1** (`AUD-BE-06`), **P2** (`AUD-BE-09`) ; `P2` : **Critique** (UTF-8), **Haute** (`multipart/*`) | Séparés en **`AUD-BE-13` (P0)**, **`AUD-BE-14` (P1)**, **`AUD-BE-06` (P1)** et **`AUD-BE-09` (P2)** | Évite de masquer une panique `P0` ou un corps vide `P1` sous un constat `P2` ; chaque sous-cause garde sa priorité propre. |
| `post/a7.rs` (`AUD-BE-43`) | `P2` : **Haute** (tronqué) ; `P3` : **Haute** (suite) | Fusionnés en **`AUD-BE-43` (P1 — Haute)** | Continuité exacte autour de la troncature `insert_assets`. |
| `post/ecproj.rs` (`AUD-BE-46`) | `P3` : listé (`null_parent`, `Scale`) ; `P4` : **Haute** (+ `vector.len() >= 3`) | Fusionnés en **`AUD-BE-46` (P1 — Haute)** | Dédoublonnage complet en conservant le constat 2D ajouté en `P4`. |
| `LD_LIBRARY_PATH` / `ORT_INIT` / `init_ort` (`AUD-BE-50`) | `P3` : **Critique** (`vision/inference.rs`) ; `P4` : **Critique** (`step2/engine.rs`, `step3/ecapa.rs`, `post/logo.rs`) | Fusionnés en **`AUD-BE-50` (P0 — Critique)** | Même cause racine transverse sur 5 fichiers. |
| `post/overlay.rs` deadlock vs `mov_source_window`/`pix_fmt_has_alpha` | `P4` : **Critique** (deadlock) et **Haute** (fenêtre/alpha) | Séparés en **`AUD-BE-41` (P0)** et **`AUD-BE-44` (P1)** | Sépare le blocage permanent (`P0`) du défaut d'exactitude (`P1`). |
| `step7.rs` `remove_dir_all` vs autres anomalies | `P4` : **Critique** (`remove_dir_all`) et **Haute** (garde, `delete_source`, `_ae.json`, `details.copied`, tri) | Séparés en **`AUD-BE-37` (P0)** et **`AUD-BE-38` (P1)** | Sépare la destruction de sortie finalisée (`P0`) des défauts opérationnels (`P1`). |
| `scripts/switch-rust.sh` (`AUD-BE-20`) | `P1` : absent ; `P2` : **Moyenne** | **`AUD-BE-20` (P2 — Moyenne)** | Couvert intégralement en `P2`. |
| `workflow-ingest/src/download.rs::sync_parent` | `P1` : **P2** (`AUD-BE-11`) ; `P2` : mentionné sous `download.rs` | Conservé sous **`AUD-BE-11` (P2 — Moyenne)** | Évite le doublon avec `AUD-BE-04`. |
