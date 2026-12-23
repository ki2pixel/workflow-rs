# Contre-analyse de l'audit backend — `workflow-rs`

> **Objet** : vérification indépendante des 53 constats (`AUD-BE-01` à `AUD-BE-53`) de [`audit_backend_2026-22-12.md`](audit_backend_2026-22-12.md), confrontés au code source Rust du dépôt au commit `d5ca82b` (2026-12-22).
>
> **Méthode** : chaque constat a été relu dans les fichiers cités, puis recoupé avec les décisions et contrats documentés (`AGENTS.md`, `parity/DRIFT.md`, `memory-bank/decisionLog.md`, `docs/lots/`, `docs/pipeline/`). Les comportements intentionnels ou parité assumée sont distingués des défauts accidentels. Aucun code n'a été modifié ; ce document reste volontairement non commité, comme l'audit d'origine.
>
> **Statut** : document compagnon de l'audit original, qui est conservé intact pour la traçabilité. Les corrections ci-dessous sont à reporter dans l'audit source si celui-ci est publié.

## 1. Synthèse

| Verdict | Nombre | Constats |
| --- | ---: | --- |
| **Confirmé** (constat exact et actionnable) | **36** | `01–04`, `06`, `08–10`, `13–20`, `22–25`, `28`, `29`, `31`, `33–38`, `40–42`, `45`, `46`, `49`, `51` |
| **Confirmé avec nuance ou correction** (cœur valide, détails/sévérité à ajuster) | **14** | `05`, `11`, `12`, `21`, `30`, `32`, `39`, `43`, `44`, `47`, `48`, `50`, `52`, `53` |
| **Partiel** (une partie des sous-constats est erronée ou relève d'un comportement intentionnel) | **3** | `07`, `26`, `27` |
| **Entièrement faux** | **0** | — |

**Aucun constat n'est intégralement faux.** Les 8 constats `P0` sont confirmés ; `AUD-BE-50` mérite seulement une nuance sur `post/logo.rs`. Les corrections portent surtout sur des sous-constats de `P1`/`P2` et sur la frontière entre défaut et parité documentée :

1. **`AUD-BE-26`** : le refus de `.7z` et l'exclusion de `.tar.gz`/`.tar.bz2`/`.tar.xz` sont le comportement de parité documenté `D-016` / LOT-6, pas des défauts accidentels. Les dossiers TAR comptés en `security_issues` et l'absence de `kill()` d'`unrar` restent à corriger, mais l'impact « blocage sur bombe RAR » est surévalué (le tube `stdout` est fermé avant `wait_with_output`, ce qui provoque normalement `SIGPIPE`/`EPIPE` côté `unrar`).
2. **`AUD-BE-27`** : l'étirement en `1920×1080` sans préservation du ratio est explicitement voulu par `D-088` ; seuls l'acquisition précoce de `HardwareLock` et la limite en caractères au lieu d'octets restent actionnables.
3. **`AUD-BE-07`** : l'absence de CI est une politique explicitement documentée dans `AGENTS.md` (« There is no CI; run fmt + clippy + tests manually before finishing »). Le risque de chaîne d'approvisionnement (venv externe non hashé, `ort` en RC) reste réel, mais « absence de CI » ne doit pas être présenté comme un oubli accidentel.
4. **`AUD-BE-12`** : `workflow-cli/src/main.rs` fait **2 654 lignes**, pas « ~1 200 lignes ». Les 6 tests et les bornes manquantes sont confirmés.
5. **`AUD-BE-53`** : `fingerprint_from_export` **hashe déjà le sidecar de mission auto-découvert** (`find_mission_sidecar_for_project`, test `fingerprint_changes_with_mission_sidecar`). Le défaut réel est plus étroit : `options.mission_sidecar` explicite et le repli sur le sidecar du dossier vidéo ne sont pas hachés. Par ailleurs, `check_mission` **vérifie bien** les calques `added` et leurs temps dans `.ecproj` ; le défaut est qu'il retourne `Pass` pour `decision == "review"` avec tous les `missing` en `known_absent` sans examiner les autres `reasons`.
6. **`AUD-BE-43` / `AUD-BE-44`** : l'impact de `work_area` non étendu sur le rendu n'est pas démontré par le code ; la collision de `next_id` est conditionnelle ; `probe_mov` dans `overlay.rs` retombe déjà sur `format.duration` ; `overlay_region` lit `in_point`/`out_point` et ignore `start_time`, ce qui produit bien l'échantillonnage `8..12 s` au lieu de `0..12 s` pour un `TailOverlay` de 12 s à `t = 8 s`.
7. **`AUD-BE-50`** : `post/logo.rs` initialise ORT CPU volontairement tôt (commentaire : éviter que le gate OCR charge le runtime CPU de production avant le détecteur CUDA) ; `a2_logo_detector` est `false` par défaut et absent de `config/config.toml`. L'UB `env::set_var` et la fragmentation ORT restent réelles via l'OCR A2 CUDA (`a2_ocr = true`, `a2_ocr_device = "cuda"`) et STEP2.
8. **`AUD-BE-39`** : `spawn_progress_tail` suit déjà un offset pour ne traiter que les nouveaux octets, mais appelle quand même `fs::read` sur tout le fichier toutes les 100 ms. Le correctif est de lire à partir de l'offset via `File`, pas d'ajouter un offset.
9. **`AUD-BE-47`** : un échec de `DetEngine::load_with` **ou** de `RecEngine::load_with` laisse `self.lock` stocké et provoque le repli CPU au prochain appel ; le verrou est finalement libéré à la destruction du runtime. Le chemin `preload_ocr_frames` existe déjà pour éviter le décodage sous verrou, et les gardes vidéo/métadonnées de `decide_a2` s'exécutent avant le scan des bandes.
10. **`AUD-BE-05`** : le défaut d'isolation de `email_proxy.db` n'existe que si le chemin est explicitement configuré hors `paths.base` (`WORKFLOW_EMAIL_PROXY_DB` ou `email_proxy.db` absolu) ; par défaut, `email_db_path()` le résout sous `paths.base`.
11. **`AUD-BE-32`** : seule la composante `mouthOpen` est toujours nulle ; `mouthShrugUpper`/`mouthShrugLower` continuent de contribuer à `mouth_activity`.

## 2. Tableau de vérification des 53 constats

| ID | Sévérité audit | Verdict | Vérification source et correction | Sévérité retenue |
| --- | --- | --- | --- | --- |
| **AUD-BE-01** | P0 | Confirmé | `validate_server` conditionne `allow_remote` à un `secret_key` non vide/non `dev-` jamais utilisé pour authentifier ; `worker_token` injecté dans `GET /` ; CSP `'unsafe-inline'` ; routes de lecture et `POST /api/performance/frontend` sans `authorize()`. | P0 |
| **AUD-BE-02** | P1 | Confirmé | `mission.rs` calcule des offsets sur `.to_lowercase()` puis tranche la chaîne d'origine dans `html_to_text`, `split_video_filename`, `strip_video_extension`. | P1 |
| **AUD-BE-03** | P1 | Confirmé | `hidden_temp_path` = `.{name}.tmp.{pid}` et `write_atomic` ouvre avec `File::create` (tronque, suit les symlinks, pas de `create_new`). | P1 |
| **AUD-BE-04** | P0 | Confirmé | TOCTOU `.part` (seul `exists()` testé), repli silencieux `_1000`, aucun plafond d'octets, pas de reset sur `InvalidPayload` avec reprise, `Content-Range`/`200` non validés, SSRF classé `Network`, `replace("dl=0","dl=1")` aveugle, `sanitize_filename` tolère `.`/`..`. | P0 |
| **AUD-BE-05** | P1 | Confirmé avec nuance | `validate_isolation` omet `email_proxy.db` et appelle `create_dir_all` ; `mission_overlays` relatif casse depuis `/tmp`. Nuance : le défaut/relatif est résolu sous `paths.base` par `email_db_path()` ; fuite seulement si chemin explicite hors base. | P1 |
| **AUD-BE-06** | P1 | Confirmé | `purge_retention` limité à `list(10_000)` + `parse_body` + N `DELETE` ; relectures STEP2/8 ; `sync` séquentiel sans coupe-circuit ; `EmailProxyClient::new` sans SSRF/plafond/redirections bornées ; cache TTL `index()` non clé par `limit`. | P1 |
| **AUD-BE-07** | P1 | Partiel | Couplage au venv `/mnt/venv_ext4` et `ort = "=2.0.0-rc.10"` confirmés ; les manifestes `assets/models/manifest.toml` hashent les modèles mais pas les `.so` ONNX/CUDA du venv. « Absence de CI » = politique documentée `AGENTS.md`, pas défaut accidentel. | P1 pour le couplage natif non hashé ; volet CI = décision de gouvernance |
| **AUD-BE-08** | P2 | Confirmé | `extract_lot` cherche `"lot"` sans frontière de mot (`"Pilote Ep 2 - Lot 136"` → `Some(2)`) ; décodeurs RFC 2047 valident UTF-8 avant conversion `iso-8859-1`. | P2 |
| **AUD-BE-09** | P2 | Confirmé | `cuts.rs` `trimmed.split(',')` casse les timecodes à virgule ; `strip_prefix("boundary=")` sensible à la casse ; `decode_base64` strict UTF-8 avec repli brut. | P2 |
| **AUD-BE-10** | P2 | Confirmé | 8 `std::process::exit` dans le CLI (court-circuit `Drop`, troncature modulo 256) ; `normalized_path` retombe sur le chemin brut si `canonicalize` échoue. | P2 |
| **AUD-BE-11** | P2 | Confirmé avec nuance | `/tmp/workflow-rs-hw.lock` est le défaut documenté (`HardwareConfig::default` et `config.toml`) ; `lock.rs` reste générique ; `sync_parent` synchrone dans `finalize_download` async confirmé. | P2 |
| **AUD-BE-12** | P2 | Confirmé avec correction | `main.rs` = **2 654 lignes** (pas ~1 200), 6 tests ; `validate_common` ne borne pas `a1_margin`/`a2_margin`/`default_timeout_s`/`a2_ocr_threads`/`confidence_weight` ; `start-rust.sh` ignore `WORKFLOW_SERVER_PORT` dans son URL par défaut. | P2 |
| **AUD-BE-13** | P0 | Confirmé | `decode_quoted_printable` découpe `&input[index+1..index+3]` par index d'octets, panique possible sur `=aé`. | P0 |
| **AUD-BE-14** | P1 | Confirmé | Le résultat récursif de `multipart/*` est jeté sauf si l'enfant est directement `text/plain`/`text/html`. | P1 |
| **AUD-BE-15** | P2 | Confirmé | `split_host_port` retire les crochets IPv6 sans les remettre dans `netloc` ; `decode_double_encoded` percent-décode toute l'URL sur `%3B`, peut altérer `%26`. | P2 |
| **AUD-BE-16** | P2 | Confirmé | SQLite synchrone sur Tokio (`dry_run`, `execute`) ; `used_fallback = fallback_first` faux si repli échoue puis R2 réussit ; `tracker.add` n'enregistre que `plan.url` ; `NaiveDateTime` local (DST) ; `std::sync::Mutex` dans service/tracker/webhook. | P2 |
| **AUD-BE-17** | P1 | Confirmé | `runner.rs` utilise `child.start_kill()` au lieu de tuer le groupe ; `log_writer.finish()` sauté si `try_wait` échoue ; `sequence.rs` sans garde RAII autour de `complete_sequence`/`sequence_running`. | P1 |
| **AUD-BE-18** | P1 | Confirmé | `gpu_metrics()` lance `nvidia-smi` en bloquant sans timeout/cache ; `csv_monitor_status` et `record_sequence` appellent SQLite en synchrone dans des fonctions async. | P1 |
| **AUD-BE-19** | P2 | Confirmé | `run_custom_sequence` accepte vide/doublons ; `finish_step` déduplique `sequence_completed` ; `ProgressParser::new` recompile 18 regex ; `rotate_log` garde `log.1`..`log.6` pour une boucle `1..=5`. | P2 |
| **AUD-BE-20** | P2 | Confirmé | Secrets dans `curl -H`/`env` ; timeout de `start` laisse serveur + PID ; `setsid` leader ; `is_running` ne vérifie que le PID ; `kill` sous `set -e` ; parsing TOML par `sed`. | P2 |
| **AUD-BE-21** | P1 | Confirmé avec nuance | `EDGETPU_APEX_PCI` codé en dur, `Library::symbol` non `unsafe`, clone `self.outputs` par `invoke` confirmés. Le crash au `dlclose` est un risque d'hygiène plausible, non démontré par le code. | P1 pour l'API safe non sûre/PCIe ; `dlclose` en P2 |
| **AUD-BE-22** | P2 | Confirmé | `thiserror` inutilisé dans `workflow-schema/Cargo.toml` ; `round_to` alloue une `String` et la re-parse à chaque appel. | P2 |
| **AUD-BE-23** | P0 | Confirmé | `normalize_video` appelle `remove_if_exists(video_path)` avant `move_file(temp, final)`. | P0 |
| **AUD-BE-24** | P0 | Confirmé | ZIP/TAR/RAR : erreur de membre journalisée + `continue`, retour `Ok((_, true))`, archive marquée traitée puis supprimée. | P0 |
| **AUD-BE-25** | P1 | Confirmé | `with_suffix` produit `<stem>.temp_normalize.mp4` sans extension source/ID ; échec GPU (y compris collision de nom) déclenche un réessai CPU complet. | P1 |
| **AUD-BE-26** | P1 | Partiel | `extract_tar` compte les dossiers normaux en `security_issues` et `unrar` n'est pas tué avant `wait_with_output` : confirmés. Mais `.7z` refusé et `.tar.gz`/`.bz2`/`.xz` exclus sont `D-016`/LOT-6 intentionnels ; de plus `stdout` est fermé avant `wait_with_output`, donc le blocage RAR est surévalué. | P2 pour les deux points restants ; ne pas modifier la parité sans décision |
| **AUD-BE-27** | P2 | Partiel | Étirement `scale=1920:1080` = `D-088` intentionnel, à retirer des défauts. `HardwareLock` précoce dans `run_step1` et limite 255 **caractères** au lieu de 255 octets confirmés (la doc LOT-6 dit « caractères », le pipeline dit « octets » : incohérence documentaire à trancher). | P2 pour verrou + limite en octets |
| **AUD-BE-28** | P1 | Confirmé | Retour anticipé sur `window_tx` fermé masque l'erreur d'inférence et saute `result_rx`/`inference.join()` ; invariant `stride == window - 2 * padding` non validé. | P1 |
| **AUD-BE-29** | P2 | Confirmé | `write_scenes_csv` écrit `csv.tmp` + `fs::write` + rename sans `sync_all`/`fsutil::publish` ; avertissement obsolète `extract_archives.py --normalize-only`. | P2 |
| **AUD-BE-30** | P1 | Confirmé avec nuance | Matrice dense `N×N`, scans toutes paires à chaque fusion (`O(N³)`/`O(N²)`), `max_speakers` mort, `min_cluster_embeddings` non utilisé : confirmés. L'estimation « ~450 Mo pour 1 h » n'est pas vérifiée ; les commentaires indiquent quelques centaines de fenêtres en production. | P1 prudent sous réserve de mesure de `N`, sinon P2 |
| **AUD-BE-31** | P2 | Confirmé | `FPS = 25.0` codé en dur ; deux `ffprobe` séquentiels ; PCM16 entier en RAM via `wait_with_output` ; log `<stem>.json` au lieu de `<stem>_audio.json`. | P2 |
| **AUD-BE-32** | P1 | Confirmé avec nuance | `split_csv_line` conserve les guillemets et casse l'en-tête quoté ; `mouthOpen` absent d'`ARKIT_52` donc toujours `0.0`. Nuance : `mouthShrugUpper`/`mouthShrugLower` contribuent encore à `mouth_activity` ; seule la composante `mouthOpen` est nulle. | P1 pour le CSV ; P2 pour `mouthOpen` |
| **AUD-BE-33** | P2 | Confirmé avec nuance | `-r` forcé depuis `r_frame_rate` + `stderr` `/dev/null` ; `total_frames_processed` écrit avant décodage sans `sync_parent` ; `TFLITE_INT8` quantifie `0..255` sans normalisation `[-1,1]` (latent selon l'échelle du modèle) ; underflow/panique dim nulle ; appariement glouton au 1er voisin. | P2 |
| **AUD-BE-34** | P1 | Confirmé | `write_output` utilise `.tmp` prévisible + rename sans `sync_all`/`publish` ; `FastObject` exige `String`/nombres natifs contrairement au chemin lent ; `active_speakers` non remis à `[]` quand `speaking_sources.audio == {}`. | P1 |
| **AUD-BE-35** | P2 | Confirmé | `matching_projects` teste `keyword` sur le chemin complet ; `Succès:` imprimé malgré `report.failures`. | P2 |
| **AUD-BE-36** | P2 | Confirmé | `parse_csv_segments` par `split(',')` sans BOM/guillemets ; `keyword` sur chemin complet ; faux `Succès:` ; `.ok()` avale JSON/lecture invalides dans `load_index`. | P2 |
| **AUD-BE-37** | P0 | Confirmé | `remove_dir_all(output_project_dir)` avant `copy_tree` ; échec de copie = sortie finalisée détruite/partielle. | P0 |
| **AUD-BE-38** | P1 | Confirmé | Garde `ARCHIVES_DIR` après archivage/copie ; `delete_source` non conditionné au succès ; `<stem>_ae.json` non déplacé dans `docs/` ; `details.copied` basé sur `audio.is_some()`/`tracking.is_some()` ; `read_dir` non trié. | P1 |
| **AUD-BE-39** | P1 | Confirmé avec correction | `spawn_progress_tail` suit un offset mais relit tout le fichier via `fs::read` toutes les 100 ms et déduplique par `HashSet` global non borné ; course signal/`exit(143)` y compris phase post ; `cleanup_drivers` mélange `.jsx`/`.log`. Le correctif est une lecture par offset sur `File`, pas l'ajout d'un offset. | P1 |
| **AUD-BE-40** | P2 | Confirmé | `handle_signal` signale le PID direct puis `_exit` immédiat ; `template.rs::raw_project` injecte des chemins absolus et `probe` sans repli `format.duration` ; `retention::is_safe_root` compare canonique à `HOME`/`cwd` non canoniques et omet `/media`/`/root`. | P2 |
| **AUD-BE-41** | P0 | Confirmé | `sample_mov_bounds` lit `stderr` après `wait()` sans thread de drainage ni `ChildGuard` : deadlock possible si le tampon se remplit. | P0 |
| **AUD-BE-42** | P1 | Confirmé | `post/a4.rs::split_csv_line` conserve les guillemets et ne retire pas le BOM UTF-8. | P1 |
| **AUD-BE-43** | P1 | Confirmé avec nuance | `pix_fmt_has_alpha` local incomplet (`gbrap`, `ayuv`, casse/espaces) et double `ffprobe` confirmés ; `work_area` non étendu mais impact rendu non démontré (le template met `work_area` à la durée complète) ; `comp["duration"]` utilise `plan_tail(additions)` même si l'EndCard est `skipped` alors que `outcome.tail_s` vaut `0.0` ; `next_id` ignore `max_item_id` (collision seulement si un item dépasse les IDs de calques/UID). | P1 |
| **AUD-BE-44** | P1 | Confirmé avec nuance | `overlay_region` lit `in_point`/`out_point` et ignore `start_time` ; A7 pose `start_time = in_point = ticks_start`, d'où un `TailOverlay` échantillonné sur `8..12 s` au lieu de `0..12 s` (`mov_source_window` borne le début source, pas le décalage timeline). Duplication alpha confirmée ; `probe_mov` retombe déjà sur `format.duration`. | P1 |
| **AUD-BE-45** | P1 | Confirmé | `find_docs_file` retombe sur `starts_with(stem)` (`Extrait 1` → `Extrait 10`) ; audit de durée sur somme des segments au lieu de `main_s = max(end)` ; panique worker empêche `POST_DONE`. | P1 |
| **AUD-BE-46** | P1 | Confirmé | `keys()`/`vec3()` exigent `len >= 3` et ignorent les 2D ; `parent_info` code `null_parent: true` en dur si le parent n'a pas de `Transform` ; seule `Scale` X (`value[0]`) est lue. | P1 |
| **AUD-BE-47** | P2 | Confirmé avec nuance | Échec de `DetEngine::load_with` **ou** `RecEngine::load_with` laisse `self.lock` stocké → appel suivant échoue à reprendre le verrou non réentrant et bascule CPU (verrou libéré au drop du runtime) ; `collect_ocr_evidence` verrouille le `Mutex` avant l'extraction des 12 frames (le chemin `preload_ocr_frames` existe pour l'overlap) ; matching sur sous-chaînes françaises ; `decide_a2` lance `band_candidates` avant les retours keyframé/échelles hétérogènes de `decide_impl`, mais les gardes vidéo/meta passent avant. | P2 |
| **AUD-BE-48** | P2 | Confirmé avec nuance | `cropdetect` ignore `output.status.success()` et renvoie `Ok(vec![])` ; `band_candidates_with_options` et `native_letterbox` drainent déjà `stderr` dans un thread et n'ont pas de `ChildGuard` ; division par `specs.width` sans contrôle `> 0`. | P2 |
| **AUD-BE-49** | P2 | Confirmé | `duration = (segment.duration() - 0.1).clamp(0.3, 4.0)` à `start + 0.05` déborde `segment.end` pour un segment `< 0,35 s`. | P2 |
| **AUD-BE-50** | P0 | Confirmé avec nuance | `env::set_var("LD_LIBRARY_PATH", ...)` multithread dans `vision/inference.rs` et `step2/engine.rs` ; préchargement CUDA dupliqué sans `OnceLock` (`mem::forget` volontaire pour `RTLD_GLOBAL`) ; `ORT_INIT` fragmenté ; `init_ort` CPU-only. Nuance : `post/logo.rs` initialise ORT CPU tôt **volontairement** (commentaire anti-conflit OCR) et `a2_logo_detector = false` par défaut/absent de `config.toml`. L'UB reste réelle via l'OCR A2 CUDA et STEP2. | P0 |
| **AUD-BE-51** | P1 | Confirmé | `.take(DET_MAX_CANDIDATES)` avant filtrage `DET_MIN_SIZE` ; `target_width` CTC non borné ; `build_session` retombe silencieusement sur CPU en gardant `HardwareLock` dans `A2OcrRuntime`. | P1 |
| **AUD-BE-52** | P2 | Confirmé avec nuance | Clone de `self.input` par frame ; `alias_matches` retire le tiret final (`"66M -"` → `"66m"`), donc `starts_with` matche `"66merde.mp4"` (branche préfixe avec tiret volontaire, mais trop permissive) ; `DinoEngine::load` impose `threshold == 0.50` ; `resize_bilinear` panique sur dimension nulle. | P2 |
| **AUD-BE-53** | P2 | Confirmé avec corrections | **Déjà hashé** : sidecar auto-découvert via `find_mission_sidecar_for_project` + test. **Manquant** : `options.mission_sidecar` explicite, repli `find_mission_sidecar(video, project)` (dossier vidéo), chemin absolu dans `source_logo_references_hash` (déplacer invalide), `qa/source_logo.rs::run` utilise `read_mask` sans les binaires configurés (l'autre appel de `qa/mod.rs` utilise `read_mask_with`), `parse_black_freeze` apparie des tableaux globaux par index, `template_a6` teste l'item `Footage` et non un calque actif + ignore le déclenchement mission `D-080`, `check_mission` retourne `Pass` pour `review` + `missing` tous `known_absent` sans examiner les autres `reasons` **mais vérifie bien** calques/temps `added` dans `.ecproj`, `probe_specs` lance deux `ffprobe`. | P2 |

## 3. Errata détaillées

### 3.1 `AUD-BE-07` — Séparer risque supply-chain et politique « pas de CI »

- **Confirmé** : `config/config.toml` pointe STEP2 et l'OCR A2 CUDA vers `/mnt/venv_ext4/transnet_cv5_env/lib/python3.11/site-packages/onnxruntime/capi/libonnxruntime.so.1.23.2` et les bibliothèques CUDA/cuDNN voisines. Les manifestes `assets/models/manifest.toml` et `assets/models/qa/manifest.toml` fournissent des SHA-256 pour les modèles versionnés, mais aucun manifeste n'encadre les `.so` du venv. `Cargo.toml` épingle bien `ort = "=2.0.0-rc.10"`.
- **À corriger dans l'audit** : `AGENTS.md` documente explicitement l'absence de CI (« There is no CI; run fmt + clippy + tests manually before finishing »). La recommandation « ajouter un pipeline CI » est une décision d'organisation à prendre, pas la correction d'un oubli. La formuler comme telle, ou proposer un hook local/pre-push compatible avec la politique actuelle.

### 3.2 `AUD-BE-12` — Taille réelle du CLI

- `crates/workflow-cli/src/main.rs` fait **2 654 lignes** et non ~1 200. Les 6 tests unitaires et l'absence de couverture sur `validate_retention_paths`, `audit_missions`, `load_missions_for_folders`, `mission_folders_for_step8` sont confirmés.
- `validate_common()` ne borne effectivement pas `a1_margin`/`a2_margin` (`NaN`, négatif, nul), `steps.default_timeout_s` (`0`), `a2_ocr_threads` (`0`) ni `confidence_weight`.
- `scripts/start-rust.sh` définit `URL="${WORKFLOW_RUST_URL:-http://127.0.0.1:5019}"` sans dériver `WORKFLOW_SERVER_PORT`, alors que `Config::apply_env_lookup` lit cette variable.

### 3.3 `AUD-BE-26` — Parité documentée et portée réelle

- **Comportement intentionnel (ne pas « corriger » sans décision)** : LOT-6 et `docs/pipeline/01-step1-extraction.md` documentent que le scan ne sélectionne pas `.tar.gz`, `.tar.bz2`, `.tar.xz` (`D-016`) et que `.7z` est détecté puis refusé comme format non supporté. Ces points doivent sortir de la liste des défauts.
- **Défauts restants** :
  - `extract_tar` incrémente `security_issues` pour chaque `EntryType::Directory` normal, ce qui pollue le compteur de sécurité sur tout TAR.
  - Dans `extract_rar`, sur `QuotaExceeded`, le code ferme le tube `stdout` puis appelle `child.wait_with_output()` sans `child.kill()`. L'audit parle de « blocage sur bombe RAR » : c'est plausible seulement si `unrar` n'écrit plus assez vite pour recevoir `SIGPIPE`/`EPIPE` ; le code commente d'ailleurs que fermer le tube doit permettre à `unrar` de terminer. Le risque réel est une consommation CPU/processus non maîtrisée avant sortie, pas un deadlock démontré. Sévérité proposée : **P2** pour ces deux points.

### 3.4 `AUD-BE-27` — `D-088` intentionnel

- `resize_filter` applique `scale=1920:1080:flags=lanczos` sans `force_original_aspect_ratio`. C'est le comportement voulu par `D-088` (profil uniforme 1920×1080, étirement assumé des sources non conformes) et `docs/pipeline/01-step1-extraction.md`. À retirer des défauts ; si un changement de politique est souhaité, il faut une nouvelle décision.
- Restent confirmés : l'acquisition de `HardwareLock` trop tôt dans `run_step1` (avant de savoir s'il y a des archives, tenue pendant l'extraction CPU/disque) et `sanitize.rs` qui compte `MAX_FILENAME_LENGTH = 255` en `.chars().count()` alors que `docs/pipeline/01-step1-extraction.md` annonce « 255 octets/composant » (LOT-6 dit « 255 caractères » : la documentation elle-même doit être alignée). Le risque `ENAMETOOLONG` sur noms accentués longs est réel.

### 3.5 `AUD-BE-39` — Offset déjà présent

`spawn_progress_tail` conserve un `offset` et ne pousse dans `pending` que `bytes[offset..]`, mais appelle `fs::read(&path)` qui recharge tout le fichier en mémoire à chaque cycle de 100 ms. La formulation « relecture intégrale depuis l'octet 0 » est vraie pour l'I/O, mais la recommandation « ajouter un suivi d'offset » est erronée : il faut remplacer `fs::read` par une lecture depuis l'offset (`File::seek`/`read` ou `tail`), et remplacer le `HashSet<String>` global par une déduplication bornée ou par ligne/cycle pour ne pas supprimer les lignes légitimes répétées entre projets.

### 3.6 `AUD-BE-43` / `AUD-BE-44` — Précisions A7 et overlay

- **`AUD-BE-43`** :
  - `pix_fmt_has_alpha` local dans `post/a7.rs` (et `post/overlay.rs`) omet `gbrap*` et `ayuv*` et ne normalise pas casse/espaces, contrairement à `crate::media::pix_fmt_has_alpha` : confirmé.
  - `probe_mov` lance deux `ffprobe` : confirmé.
  - `comp["work_area"]` n'est pas étendu lors d'un `EndCard`, mais le template initialise `work_area` à la durée complète : l'impact de troncature au rendu est une hypothèse, pas un fait établi par le code. À formuler comme « incohérence de métadonnées à vérifier côté renderer ».
  - `insert_assets` calcule `comp["duration"] = main_s + plan_tail(additions)` à partir de toutes les additions, même si l'EndCard a été `skipped` (déjà présente) ; `outcome.tail_s` est bien remis à `0.0` dans ce cas. Confirmé.
  - `output["next_id"] = max(max_layer_id, max_uid) + 1` ignore `max_item_id`. Une collision n'arrive que si un item a un ID supérieur aux IDs de calques/UID existants. À nuancer.
- **`AUD-BE-44`** :
  - `overlay_region` lit `in_point`/`out_point`, pas `start_time` ; A7 écrit `start_time = in_point = ticks_start`. Pour `TailOverlay` de 12 s sur une vidéo de 20 s (`start_s = 8`, `end_s = 20`), l'échantillonnage devient `8..12` au lieu de `0..12`. Confirmé.
  - `probe_mov` dans `post/overlay.rs` retombe déjà sur `format.duration` (contrairement à `template.rs::probe`, visé par `AUD-BE-40`).

### 3.7 `AUD-BE-47` — Verrou OCR et préchargement

- `A2OcrRuntime::engines()` stocke `self.lock = Some(lock)` dès l'acquisition, avant `DetEngine::load_with` et `RecEngine::load_with`. Un échec de **l'un ou l'autre** laisse le verrou dans `self.lock` et les moteurs à `None` ; l'appel suivant retente `HardwareLock::acquire(..., false)` sur un verrou non réentrant déjà détenu, échoue, et bascule sur CPU. Le verrou est finalement relâché au `Drop` du runtime. L'audit limite à tort le cas à un échec de `RecEngine`.
- `collect_ocr_evidence` prend le `Mutex<A2OcrRuntime>` avant de choisir entre `FrameCache`, `PrecomputedOcrFrames` et `grab_frame` ; le décodage sous verrou ne concerne donc que le chemin sans frames préchargées. Le chemin `preload_ocr_frames` existe déjà pour l'overlap A1/A2.
- `decide_a2` exécute bien `band_candidates_with_options` avant `decide_impl` (qui retourne tôt sur segments keyframés ou échelles hétérogènes), mais les gardes `video` absente et `meta` hors `1080×1920` s'exécutent avant le scan. La formulation « sur segments keyframés ou échelles hétérogènes, `decide_a2` exécute le scan » est donc vraie pour ces deux cas seulement, pas pour les entrées invalides.

### 3.8 `AUD-BE-50` — `post/logo.rs` et production

- L'UB `env::set_var("LD_LIBRARY_PATH", ...)` en contexte multithread est confirmée dans `vision/inference.rs::configure_library_paths` (appelé par `init_ort_with_cuda` pour CUDA) et dans `step2/engine.rs::configure_library_paths`.
- `preload_cuda_libraries` et `discover_nvidia_libs` sont dupliqués et non protégés par `OnceLock` ; `std::mem::forget(library)` est volontaire pour garder les bibliothèques chargées en `RTLD_GLOBAL`, mais chaque appel répète les `dlopen`/fuites de handles.
- `ORT_INIT` est distinct dans `vision/inference.rs` et `step3/ecapa.rs` ; `step2/engine.rs` appelle `ort::init_from`/`ort::init` à chaque `TransNetEngine::load` sans `OnceLock` partagé.
- `vision/logo_detector.rs` et `post/logo.rs` appellent `init_ort` (CPU) au lieu de `init_ort_with_cuda`. Pour `post/logo.rs`, c'est **intentionnel et commenté** : initialiser ORT CPU avant l'OCR évite que le gate OCR charge le runtime CPU de production et empêche ensuite le détecteur CUDA de changer de bibliothèque. Pour `logo_detector.rs`, le chemin CUDA repose sur le préchargement externe/`LD_LIBRARY_PATH` et ne fait pas son propre préchargement.
- En production, `a2_logo_detector` est `false` par défaut et absent de `config/config.toml` (commentaire explicite : détecteur YOLOX désactivé). Le risque P0 reste entier via `a2_ocr = true`/`a2_ocr_device = "cuda"` et STEP2 CUDA.

### 3.9 `AUD-BE-52` — Alias préfixe

`alias_matches` a deux branches : si l'alias se termine par `-`, il retire les tirets finaux et fait un `starts_with` sur le nom source en minuscules ; sinon il normalise et fait un `contains`. Pour `"66M -"`, la branche préfixe donne `prefix = "66m"` et matche `"66merde.mp4"`. Le tiret final est donc volontairement un marqueur de préfixe, mais le préfixe nu est trop permissif par rapport à `a1::is_66_minutes` qui exige des délimiteurs. La correction doit préserver la sémantique préfixe tout en exigeant un séparateur après `"66m"`.

### 3.10 `AUD-BE-53` — Cache QA, sidecar et `check_mission`

- `cache::fingerprint_from_export` hashe le sidecar retourné par `find_mission_sidecar_for_project(project)` (recherche `<docs>/<stem>_mission.json` à côté du projet) et le test `fingerprint_changes_with_mission_sidecar` couvre ce cas.
- Ne sont **pas** hachés : `options.mission_sidecar` explicite, et le sidecar trouvé par `find_mission_sidecar(video, project)` quand le projet est absent ou que le sidecar est dans le dossier `docs/` du parent de la vidéo. `run_qa` résout ce sidecar et le passe à Stage 0, mais la clé de cache ne le connaît pas : modifier un sidecar explicite ou dossier vidéo peut réutiliser un cache obsolète.
- `source_logo_references_hash` inclut `path.to_string_lossy()` (chemin absolu) avant le contenu : déplacer le dossier de références invalide le cache. Confirmé.
- `qa/source_logo.rs::run` appelle `overlay::read_mask(project)` (binaires par défaut) au lieu de `read_mask_with(project, &options.ffmpeg, &options.ffprobe)` ; `qa/mod.rs` utilise bien `read_mask_with` pour l'autre contrôle. Confirmé.
- `parse_black_freeze` collecte `starts`, `ends`, `durations` par regex globales puis les apparie par index ; des événements entrelacés ou des durées partielles désalignent les intervalles. Confirmé.
- `template_a6` : `check_project` calcule `has_sdm_logo = ecproj::find_item_by_name(&doc, "sdm.png", "Footage").is_some()`, donc vérifie la présence de l'asset dans les items, pas un calque actif de la composition ; et le contrôle ne reçoit pas le sidecar de mission, donc n'implémente pas le déclenchement `D-080` (`mission_template`). Confirmé.
- `check_mission` : le retour `Pass` anticipé se produit seulement si `decision == "review"` **et** `missing` non vide **et** tous les manquants sont dans `known_absent` ; il ignore alors les autres `reasons`. En revanche, quand `added` est non vide et qu'un projet est fourni, le code charge `.ecproj`, cherche chaque calque et compare `start_time`/`out_point` aux `start_s`/`end_s` attendus (±0,041 s). L'affirmation « sans contrôler la présence réelle des calques `added` dans le `.ecproj` » est donc **fausse** et doit être retirée.
- `probe_specs` lance deux `ffprobe` (`detect::probe_video` puis `probe_audio_codec`). Confirmé.

## 4. Sévérités retenues

| ID | Audit | Retenue | Justification |
| --- | --- | --- | --- |
| `AUD-BE-07` | P1 | **P1** (périmètre réduit) | Couplage natif non hashé et `ort` RC : risque supply-chain P1. Le volet « absence de CI » est une politique documentée, pas un défaut. |
| `AUD-BE-21` | P1 | **P1 + P2** | API `Library::symbol` safe non sûre et blocage USB : P1. Crash `dlclose` non démontré : P2 (hygiène). |
| `AUD-BE-26` | P1 | **P2** | Parité `D-016` retirée ; restent faux comptage TAR et `unrar` non tué (durcissement, deadlock non démontré). |
| `AUD-BE-27` | P2 | **P2** (périmètre réduit) | `D-088` retiré ; restent verrou précoce et limite 255 octets. |
| `AUD-BE-30` | P1 | **P1 conditionnelle** | P1 si `N` peut atteindre plusieurs milliers ; P2 si la production reste à quelques centaines de fenêtres (à mesurer, l'estimation 450 Mo n'est pas sourcée). |
| `AUD-BE-32` | P1 | **P1 + P2** | CSV quoté bloquant : P1. Composante `mouthOpen` toujours nulle : P2. |
| `AUD-BE-50` | P0 | **P0** | UB `env::set_var` et fragmentation ORT confirmées sur les chemins de production (OCR CUDA, STEP2). Nuance `post/logo.rs` sans changement de sévérité. |
| `AUD-BE-53` | P2 | **P2** | Cœur du constat confirmé, mais périmètre corrigé (sidecar auto déjà hashé, `added` déjà vérifié). |

Les autres constats conservent leur sévérité d'origine. En particulier, les 8 `P0` restent `P0` : aucune remise en cause de la criticité n'a été trouvée.

## 5. Plan de remédiation corrigé

### P0 — Critique (inchangé sur le fond)

- [ ] **AUD-BE-01** — Vraie authentification avant `GET /` (ou retirer le faux garde-fou `secret_key` et exiger un reverse proxy authentifiant), protéger les routes ouvertes via `authorize()`, resserrer la CSP.
- [ ] **AUD-BE-04** — Réservation atomique destination/`.part`, `max_download_bytes`, reset sur `InvalidPayload` avec reprise, validation `Content-Range`, SSRF classé `Auth`, `dl=1` via `query_pairs`, rejet `.`/`..`/points de tête.
- [ ] **AUD-BE-13** — Lire les nibbles depuis les octets dans `decode_quoted_printable` (pas de slicing `&str` par index).
- [ ] **AUD-BE-23** — Déplacer le temporaire vers la destination finale avant de supprimer la source dans `step1/normalize.rs`.
- [ ] **AUD-BE-24** — Faire échouer l'archive dès qu'un membre échoue ; ne jamais marquer traitée/supprimer une archive partielle.
- [ ] **AUD-BE-37** — Copier dans un dossier temporaire voisin avant remplacement atomique de `output_project_dir`.
- [ ] **AUD-BE-41** — Drainer `stderr` dans un thread dédié et enregistrer `ffmpeg` dans `ChildGuard` dans `sample_mov_bounds`.
- [ ] **AUD-BE-50** — Supprimer `env::set_var` multithread et centraliser un `OnceLock` ORT + préchargement CUDA partagé ; conserver l'initialisation précoce intentionnelle de `post/logo.rs` dans le nouveau mécanisme.

### P1 — Haute

- [ ] **AUD-BE-02**, **AUD-BE-03**, **AUD-BE-05**, **AUD-BE-06**, **AUD-BE-07** (volet venv/ORT uniquement), **AUD-BE-14**, **AUD-BE-17**, **AUD-BE-18**, **AUD-BE-21**, **AUD-BE-25**, **AUD-BE-28**, **AUD-BE-30** (si `N` élevé), **AUD-BE-32** (volet CSV), **AUD-BE-34**, **AUD-BE-38**, **AUD-BE-39**, **AUD-BE-42**, **AUD-BE-43**, **AUD-BE-44**, **AUD-BE-45**, **AUD-BE-46**, **AUD-BE-51**.

### P2 — Moyenne

- [ ] **AUD-BE-08**, **AUD-BE-09**, **AUD-BE-10**, **AUD-BE-11**, **AUD-BE-12**, **AUD-BE-15**, **AUD-BE-16**, **AUD-BE-19**, **AUD-BE-20**, **AUD-BE-22**, **AUD-BE-26** (dossiers TAR + `unrar`, hors parité), **AUD-BE-27** (verrou + 255 octets, hors `D-088`), **AUD-BE-29**, **AUD-BE-31**, **AUD-BE-33**, **AUD-BE-35**, **AUD-BE-36**, **AUD-BE-40**, **AUD-BE-47**, **AUD-BE-48**, **AUD-BE-49**, **AUD-BE-52**, **AUD-BE-53**.

### Comportements intentionnels à ne pas « corriger » par réflexe

| Décision / contrat | Portée | Conséquence pour l'audit |
| --- | --- | --- |
| `D-016` / LOT-6 | `.tar.gz`, `.tar.bz2`, `.tar.xz` non scannés ; `.7z` détecté puis refusé | Retirer ces points d'`AUD-BE-26` ; toute évolution demande une nouvelle décision. |
| `D-088` | Normalisation forcée `1920×1080` par étirement | Retirer le volet ratio d'`AUD-BE-27`. |
| `D-010` | `.mov` alpha préservé à l'octet près | Ne pas proposer de réencodage des MOV préservés. |
| `D-080` | Template déclenché par mission non ambiguë | Le QA `template_a6` doit suivre cette règle ; c'est bien un manque QA, pas un comportement à préserver. |
| Politique « pas de CI » | `AGENTS.md` : fmt/clippy/tests manuels | Reformuler `AUD-BE-07` en risque supply-chain et décision de gouvernance. |
| `post/logo.rs` | Initialisation ORT CPU précoce volontaire | Ne pas la traiter comme un oubli ; l'intégrer au mécanisme centralisé. |
| `a2_logo_detector = false` | Détecteur YOLOX désactivé en production | Le risque `AUD-BE-50` reste porté par l'OCR A2 CUDA et STEP2. |

## 6. Recommandations pour l'audit original

1. **Conserver la liste P0 telle quelle**, avec la nuance `post/logo.rs` sur `AUD-BE-50`.
2. **Corriger les errata** `AUD-BE-07`, `12`, `26`, `27`, `39`, `43`, `44`, `47`, `50`, `53` ; mettre à jour le tableau de synthèse, les fiches détaillées et le plan de remédiation.
3. **Déplacer `AUD-BE-26` en P2** et retirer les sous-constats de parité `D-016`/LOT-6 de la liste des bugs.
4. **Retirer le volet ratio d'`AUD-BE-27`** et trancher la contradiction documentaire 255 caractères (LOT-6) vs 255 octets (pipeline).
5. **Réécrire `AUD-BE-53`** pour cibler le sidecar explicite et le repli dossier vidéo, et retirer l'affirmation erronée sur la vérification des calques `added`.
6. **Ajouter une mention de méthode** dans l'audit original précisant que les décisions documentées (`D-010`, `D-016`, `D-065`, `D-080`, `D-088`, politique sans CI) ont été relues avant qualification.
