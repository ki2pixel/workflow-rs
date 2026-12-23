# workflow-rs

Réécriture Rust du pipeline `workflow_mediapipe`. Rust est le seul backend de
production depuis le 2026-10-23 ; le dépôt Python legacy est archivé dans
`/home/kidpixel/workflow_mediapipe.zip` puis supprimé du disque (D-086). Le
lot 0 a validé le pont matériel Coral, le contrat d'environnement et le
harnais de parité.
Le lot 1 est terminé : le socle Rust, la configuration TOML, STEP5
audio/vidéo, STEP6 (`_ae.json`), le pont After Effects (`cuts` et
`analyze_manifest`), STEP7 (finalisation) et STEP8 (EffectCraft via
`effectcraft-cli`) sont opérationnels. Le post-traitement A5/A6/A7 est
intégré après STEP8 : le projet brut reste intact et un second
`_assist.ecproj` est toujours publié avec ses rapports.
Le lot 2 ajoute STEP2 TransNetV2 en ONNX Runtime CUDA, avec un CSV identique à
la production sur les quatre cas du corpus. Le lot 3 porte STEP4 sur Coral
Edge TPU : BlazeFace, FaceMesh, blendshapes, EfficientDet, suivi et détection
de parole, avec un JSON identique à la production sur `face_pan`, `real_244`
et `real_245`. Le lot 4 porte STEP3
sur Coral Edge TPU : VAD YAMNet Split, embeddings ECAPA-TDNN et AHC, avec un
`_audio.json` identique à la production sur `vox`, `real_244` et `real_245`.
Le lot 5 ajoute le serveur d'orchestration Rust (initialement sur 5004,
désormais sur le port 5019 depuis D-089), avec état
thread-safe, contrat de polling, séquence, arrêt, SQLite et verrou isolés, et
exécution des étapes par sous-processus `workflow-cli`. Le lot 6 porte STEP1 :
extraction sécurisée des archives et normalisation MP4 / H.264 / 1920×1080 /
25 fps (D-088). Les
huit étapes disposent désormais d'une implémentation Rust ; aucune commande
Python n'est lancée en repli. Le lot 8 porte l'ingestion : moniteur webhook,
normalisation d'URL, historique SQLite, cooldown des échecs, téléchargement
R2/Dropbox reprenable et statuts CSV. Le moniteur est désactivé par défaut ;
il est actif sur l'instance de production depuis le 2026-10-23, après import
de l'historique. Le lot 10 ajoute le contrôle QA read-only
`workflow-cli qa run` après export humain : Stage 0 déterministe, Stage 1 OCR
sous-titres et logos (PP-OCRv6), masque des overlays `.ecproj`, visage
YuNet et vérificateur visuel DINOv2 actif par défaut (opt-out), `qa.json`
séparé de l'`audit.json`. Un `pass` complet avec les contrôles requis
exécutés est éligible à l'auto-approbation.
La chaîne STEP1 → STEP8 est
validée sur une archive réelle (`1720 Camille.zip`). La validation Windows du
pont et du JSX After Effects est abandonnée (D-022) : la production cible
Linux et le panneau CEP continue d'appeler Python.

## État

- Interface : tableau de bord web Vuexy v10.11.1 / Bootstrap 5.3.5 (`assets/web`,
  mode sombre par défaut, CSP stricte hors-ligne, jauge Disque, nom GPU et carte
  Webhook — D-085, D-084) ; aucun client desktop natif n'est maintenu (D-028).
  Le frontend Python legacy est archivé dans `workflow_mediapipe.zip` (D-086).
- Lot 0.1 validé : `libtensorflowlite_c.so` compilé, BlazeFace et FaceMesh identiques au bit près aux références Python, 10 000 invocations stables.
- Lot 0.2 terminé : contrat d'environnement et table de correspondance des clés.
- Lot 0.3 terminé : 23 cas de parité, 14 étapes réelles sur quatre projets (244, 245, 249, 250) identiques à la production, 9 cas synthétiques déterministes.
- Lot 1.1 terminé : workspace `workflow-core` / `workflow-schema` /
  `workflow-steps` / `workflow-cli`, configuration TOML typée, CLI de
  validation, réducteur audio STEP5 avec en-tête avant le tableau.
- Lot 1.2 terminé : réducteur vidéo STEP5 en streaming, analytics et alignement
  temporel, chemin rapide typé pour les STEP4 bruts.
- STEP5 audio et vidéo sont identiques à la production sur les quatre projets
  (244, 245, 249, 250). STEP4 brut pour 244/245 ; idempotence sur 249/250.
- Performance release : 0,096 s (5,9×) sur 244, 0,101 s sur 245, 0,072 s sur
  249, 0,039 s sur 250, RSS 16 Mio. Détail et décision ouverte dans
  `docs/lots/LOT-1-STEP5.md`.
- Lot 1.3 terminé : STEP6 `_ae.json` avec index tracking/audio, enrichissement
  `is_speaking`/`tier`, parse CSV et recommandations de segments. Identique à la
  production sur les quatre projets ; 0,108 s et 44 Mio sur 244.
- Shadow STEP5/6 : cible de dix projets atteinte, 57/57 vérifications
  identiques sur 19 vidéos (148, 151, 152, 244, 245, 249, 250, 253, 254, 257),
  sans écriture dans `/mnt/cache`. Le passage `--prefer-raw` reproduit aussi les
  19 `_tracking.json` depuis les STEP4 bruts. Détail dans
  `docs/lots/LOT-1-SHADOW.md`.
- Lot 1.4 terminé : `workflow-bridge` pour les cuts CSV et `analyze_manifest`.
  Parité sur 273 calques, les quatre entrées `_ae.json` et les overrides de
  configuration ; cuts 21× plus rapide que Python.
- Lot 1.5 terminé : STEP7 archive par SHA-256, copie vers `/mnt/cache`,
  normalisation `docs/`, manifeste lu par STEP8. Test réel sur une copie du
  projet 250 : `docs/` identique, empreinte vidéo identique.
- Lot 1.6 terminé : STEP8 pilote `MediaSolution.jsx` en headless avec
  `effectcraft-cli`, sans pont Python ni application. Le projet 250 a produit
  un `.ecproj` ouvrable (82 segments, 1080×1920, 25 fps, 133 s) et la
  progression `MS_BATCH_*` est relayée en direct.
- Post-traitement A5/A6 puis A7 intégrés après STEP8 : A1 letterbox noir, A2 bannière
  basse, A3/A4 en revue, A6 template SDM. Le brut `<vidéo>_9x16.ecproj` reste
  inchangé ; `<vidéo>_9x16_assist.ecproj` et `post.json`/`review.json`/
  `audit.json` sont toujours produits. Validation 295 au pixel (0/255) et
  parité de décisions avec le prototype sur 268/187/191/181. Depuis D-051,
  un gate OCR A2 opt-in (`a2_ocr = false` par défaut dans le code, activé en
  production depuis D-055) confirme un bandeau texte stable
  ou oppose un veto aux sous-titres changeants ; la preuve est ajoutée sous
  `details.ocr`, sans changer le schéma `post.json`. Depuis D-087, le
  post-traitement parallélise les `cropdetect` A1 (`workers = 24`), les frames
  OCR (préchargées et partagées sur le lot), le scan A2 (`a2_band_threads = 64`,
  `overlap_stages = true`) et passe PP-OCRv6 sur CUDA (`a2_ocr_device = "cuda"`
  via le runtime TransNet `python3.11`, repli CPU
  `vendor/libonnxruntime.so.1.23.2`), ramenant `237/264/266/271/273` de
  91,8 s à 28,2 s à parité stricte. Détail dans
  `docs/lots/LOT-9-POST-STEP8.md`. Depuis D-052, un registre spatial versionné
  des logos de programme annote A2 (`a2_logo_prior`, désactivé par défaut) ;
  D-062 l'active en pilote dans `config/config.toml`, tandis que
  `a2_logo_detector` reste `false`. Le registre retire le texte
  du logo du groupe OCR dominant, neutralise le veto logo seul quand un
  overlay déclaré cache le logo, et alimente le QA (`--source-logo`) sans
  jamais recadrer ni masquer. Le QA peut confirmer localement les pixels
  (`--source-logo-visual`, crops externes via `--source-logo-references`) ;
  30 émissions, 21 clean feeds et 9 émissions sans logo. Depuis le lot B2,
  un détecteur YOLOX-Nano 416 (`a2_logo_detector = false`) ajoute
  `details.logo_detector` aux décisions A2 (clusters, persistance, logos
  inconnus, latence) sans modifier aucune action. Depuis B2.1, l'association
  temporelle stricte puis animée et un cache de frames partagé avec le gate
  OCR complètent l'annotation, toujours sans effet sur les décisions ; le
  détecteur reste désactivé par défaut.
- Depuis D-064, A7 associe les logos de mission des emails
  (`email_proxy.php`) au projet assisté : cache SQLite dédié, validation
  stricte 1080×1920 alpha, end-card `.mov` court avec PNG, plein durée pour un
  MOV long, `review` sans placement deviné, `Pas de logo` sans suppression.
  Actif seulement avec `email_proxy.enabled` et
  `steps.step8.post.mission_overlay` ; sidecar
  `<stem>_mission.json` et bloc `mission` additif. Depuis D-065, le parseur
  fusionne les lignes coupées, résout les alias historiques, accepte
  `Logo <nom>`/`(yaq.png)`, traite `lphdf.png` en `known_absent`, ajoute
  `tail_overlay` (comp non prolongée, audio coupé, revue si trop court) et
  passe le sidecar en `schema: 2`. Depuis D-066, la banque centrale
  `assets/mission_overlays/` sert de repli après `docs/` : local exact →
  local normalisé → banque exacte → banque normalisée → alias → revue, avec
  `source: local_docs|central_fallback`. Depuis D-069, un asset local présent
  mais corrompu ou hors profil déclenche une re-sonde de la banque : si
  l'homologue central est sain, l'asset est inséré en `central_fallback` avec
  le warning `local_asset_corrupted_fallback_used` ; sinon la mission reste en
  `review` sans régression. Depuis D-067, le QA masque aussi les
  habillages `.mov` alpha (échantillonnage 12–24 frames, `kind: "mov"`,
  schéma QA `1.5.0`, cache 12) et le corpus complet est benchmarké par
  période et format. Détail dans
  `docs/lots/LOT-12-A7-MISSIONS.md`,
  `docs/lots/LOT-12.1-PARSEUR-ALIAS-TAIL.md`,
  `docs/lots/LOT-12.2-BANQUE-CENTRALE.md` et
  `docs/lots/LOT-12.3-BENCHMARK-QA-MOV.md`.
- Depuis D-056, A1 vise une marge de 1,015, A2 peut appliquer une bande basse
  partielle de 35–50 % confirmée par OCR, A3 filtre les revues sous 250 px /
  2 clés et signale la haute confiance, A4 tague les flashes probables et A5
  classe les revues de couverture comme résolues. R2 (`a1_defer_on_a3`) et R6
  (`a3_relaxed_gap`) restent opt-in, désactivés par défaut ; ils ont été
  validés sur copies (68/54/356) le 2026-11-08.
- Depuis D-082 / D-083 (2026-11-22), les cinq garde-fous Corpus 4 post-STEP8
  (désactivés par défaut dans le code) sont activés en production dans
  `config/config.toml` : `a1_native_ambiguous_guard` (second avis natif
  950–990 px), `a1_66m_prior` (`66 Minutes` → `review`), `a2_review_triage`
  (triage conservateur des revues A2), `a2_emission_priors` (`"Un Jour Un Doc"`
  en `review_banner_apply`, `"Les Marseillais"` en `review_only`, résolution en
  cascade source → stem → mission → PNG unique de `docs/`) et
  `a7_global_fallback` (repli inter-lots borné à `[génération − 30 j,
  génération + 1 j]`, retrait des préfixes de régie et matching flou
  Dice ≥ 0,75 / Jaccard ≥ 0,60).
- Depuis D-080 (`mission_template = true` en production), une mission unique du
  lot demandant exclusivement `sdm.png` déclenche le template direct SDM et A6
  même sans préfixe dans le nom ; depuis D-081, `MediaSolution.jsx` tolère les
  `%` non encodés (`safeDecodeURI`) et STEP8 publie le rapport d'échec même
  lorsqu'une erreur survient à l'étape 1 (`file.runScript`).
- Depuis D-063, A1 rétrograde en `review` (confiance 0,4) tout `apply` dont
  une barre latérale gauche ou droite atteint
  `arrondi(32 × hauteur_source / 1080)` : 32 px en 1080p, 21 px en 720p,
  64 px en 4K. `details.lateral_min` est additif. Le rejeu réel rétrograde
  7/7 segments pillarbox du corpus 248 ; sur 380 `apply` appariés, 19 sont
  rétrogradés (dont 12 à ±2 pts) et 354 restent inchangés. Détail :
  `docs/lots/LOT-11-A1-VETO-LATERAL.md`.
- Bypass direct : quand `steps.step8.post.direct = true`, les vidéos
  préfixées par `template_prefixes` (`M6 - SDM - ` ou `SDM - `) et celles de
  `archive_only_prefixes` (`W9 - LPHDF`) au profil 1920×1080 25 fps sautent
  STEP2–STEP6 ; STEP7 synthétise un `_scenes.csv` mono-segment. SDM produit
  le brut + A6 sans panel ; LPHDF ne produit aucun `.ecproj`, seul le CSV est
  archivé. Validé sur 295 (pixel), 340, 341, 116 (`SDM - `) et des lots
  mixtes ; les sorties non-bypass restent identiques.
- Lot 2 terminé : STEP2 TransNetV2 en `ort` CUDA, FFmpeg `rawvideo` via
  `tokio::process`, fenêtres 100/50/25 et sortie CSV identique sur
  `cuts`, `short_2997`, `real_244` et `real_245`. Débit supérieur à la baseline
  sur les quatre cas ; VRAM pic sous la baseline. Détail dans
  `docs/lots/LOT-2-STEP2.md`.
- Lot 3 terminé : STEP4 Coral Edge TPU avec modèles co-compilés BlazeFace et
  FaceMesh, crop affine 192×192, 52 blendshapes filtrées One-Euro, EfficientDet
  avec hystérésis, suivi `obj_N`, détection de parole et JSON en streaming
  atomique. Parité complète à `1e-6` sur `face_pan`, `real_244` et `real_245` ;
  blendshapes à `5,96e-7`, objets IoU 1,0, RSS 199,5 Mio sur `real_244`.
  Détail dans `docs/lots/LOT-3-STEP4.md`.
- Lot 4 terminé : STEP3 YAMNet Split Coral, frontend log-mel NPY, VAD médian
  avec hangover, ECAPA-TDNN ONNX CPU, AHC average et writer JSON atomique.
  JSON brut identique sur `vox_2spk`, `real_244` et `real_245` ; projection
  STEP5 audio identique sur les deux projets. Le chemin CPU YAMNet reste un
  mode de test explicite. Détail, performance et limites dans
  `docs/lots/LOT-4-STEP3.md`.
- Lot 5 terminé : `workflow-server` (axum) expose le contrat de polling sur
  le port 5019 (initialement 5004, déplacé par D-089), avec base et racine Rust, verrou matériel `hardware.lock_path`,
  séquence sérialisée, arrêt SIGTERM, timeout et logs. STEP5/STEP6 disposent
  d'un mode batch ; 12/12 artefacts identiques aux copies de production 244,
  245, 249 et 250. Détail dans `docs/lots/LOT-5-ORCHESTRATOR.md`.
- Lot 6 terminé : STEP1 Rust extrait les archives ZIP/RAR/TAR avec
  assainissement des chemins, réinitialisation mensuelle et suppression après
  succès, puis normalise les vidéos (ffprobe, GPU avec repli CPU, `yadif`,
  profil 1920×1080 avec redimensionnement des sources 4K/720p, D-088) en
  préservant les `.mov` alpha ou listés. Validation réelle sur une archive
  synthétique et via le serveur 5004. Détail dans `docs/lots/LOT-6-STEP1.md`.
- Lot 7 terminé : séquence STEP2 → STEP8 sur une copie de 244, STEP5/6
  rejoués sur les artefacts Rust avec `_ae.json`, `_audio.json` et
  `_tracking.json` identiques sémantiquement à la production, puis bascule
  contrôlée 5003/5004 avec rollback vérifié (historique, D-086). Détail dans
  `docs/lots/LOT-7-INTEGRATION.md`.
- Lot 8 terminé : ingestion webhook, normalisation d'URL, historique SQLite,
  échecs/cooldown, téléchargement `.part` + `Range`, validation ZIP et routes
  `/api/csv_*`. Import réel de 911 URL identiques à la base Python, audit de
  normalisation à 0 changement, webhook réel à 462 enregistrements. Le dernier
  lien du webhook (`276 Camille.zip`, 175 Mo) a été téléchargé via R2 puis via
  Dropbox, et le moniteur a été validé bout en bout sur une base isolée, y
  compris le repli R2 → Dropbox. Détail dans `docs/lots/LOT-8-INGESTION.md`.
- Synchronisation Python ↔ Rust (historique, décommissionnée par D-086) :
  `workflow-cli sync` fusionnait l'historique, la liste STEP1 et les analyses
  STEP7 avant chaque bascule. Première fusion réelle le 2026-10-23 : 911 URL,
  96 archives traitées et 640 hash STEP7 (1,8 Go) de chaque côté. Détail dans
  `docs/exploitation/SYNC-BACKENDS.md`.
- Validation isolée de bout en bout le 2026-10-23 : téléchargement HTTP →
  STEP1 → STEP7 → sync, puis corpus 153, 154, 155, 156, 158, 159 et 1720
  préparés ; shadow STEP5/6 162/162 sur 20 projets.
- Chaîne complète validée : STEP1 → STEP8 sur `1720 Camille.zip` (8/8 étapes,
  4 `.ecproj`, aucune écriture dans `/mnt/cache`). Détail dans
  `docs/validation/VALIDATION-STEP1-8.md`.
- Validation Windows/After Effects abandonnée (D-022) : le pont Python et le
  panneau CEP restent en place, sans dépendance Rust.
- Modèles de production copiés dans `assets/models/` avec manifeste SHA-256 ;
  les binaires restent locaux, seuls le manifeste et le README sont versionnés.
- `crates/workflow-tpu` : chargement dynamique de `libtensorflowlite_c.so` et de
  `libedgetpu.so.1`, session transactionnelle, binaire de spike.

## Documents

- `docs/README.md` : index de la documentation, taxonomie et guide d'orientation.
- `docs/architecture/CONTRAT-ENVIRONNEMENT.md` : routes, états, schémas, fichiers, intégrations.
- `docs/architecture/CONTRAT-EMAIL-PROXY.md` : contrat API `email_proxy.php` et schémas de missions A7.
- `config/config.toml` : configuration typée ; secrets par variables d'environnement.
- `config/env.map.toml` : correspondance historique entre l'ancien `.env` et `config/config.toml` (gelée par D-086).
- `assets/models/manifest.toml` : rôles, tailles et SHA-256 des modèles copiés.
- `docs/lots/LOT-1-STEP5.md` : parité, performance et limites du port STEP5.
- `docs/lots/LOT-1-STEP6.md` : parité, performance et limites du port STEP6.
- `docs/lots/LOT-1-SHADOW.md` : validation shadow STEP5/STEP6 et limite des projets disponibles.
- `docs/lots/LOT-1-BRIDGE.md` : parité et limites du pont After Effects.
- `docs/lots/LOT-1-STEP7.md` : archivage, publication et manifeste STEP7.
- `docs/lots/LOT-1-STEP8.md` : pilotage headless EffectCraft, gate scripting, timeout, annulation et hook A5/A6.
- `docs/lots/LOT-9-POST-STEP8.md` : post-traitement A5/A6, projet `_assist`, artefacts, template SDM, optimisation A1/A2 et OCR CUDA (D-087) et validations.
- `docs/lots/LOT-12-A7-MISSIONS.md` : logos de mission email A7, cache, sidecar et classification MOV.
- `docs/lots/LOT-12.1-PARSEUR-ALIAS-TAIL.md` : parseur (lignes coupées, parenthèses, `\'`), alias, `known_absent`, `tail_overlay` et sidecar `schema: 2`.
- `docs/lots/LOT-12.2-BANQUE-CENTRALE.md` : banque centrale `assets/mission_overlays`, ordre de résolution local/banque, provenance, reprise sur asset local corrompu (D-069) et validation 1080×1920.
- `docs/lots/LOT-12.3-BENCHMARK-QA-MOV.md` : benchmark stratifié du corpus, masque QA des MOV alpha (`kind: "mov"`, schéma 1.5.0/cache 12) et canari de 20 missions réelles.
- `scripts/audit-a7-benchmark.py` : consolidation Markdown d'un audit `email audit --json` par période et format.
- `docs/lots/LOT-10-QA.md` : contrôle QA read-only, Stage 0, OCR PP-OCRv6, logos avec masque `.ecproj`, vérificateur DINOv2 actif par défaut (opt-out), visage YuNet, `qa.json`, auto-approbation, seuils et limites v1.
- `docs/lots/LOT-11-A1-VETO-LATERAL.md` : veto latéral A1 sur les sources pillarboxées, seuil proportionnel à la hauteur et validation sur le corpus 248.
- `docs/lots/LOT-2-STEP2.md` : moteur TransNetV2 ONNX Runtime, parité et mesures STEP2.
- `docs/lots/LOT-3-STEP4.md` : cascade Coral STEP4, parité, performance, backend CPU de test et limites.
- `docs/lots/LOT-4-STEP3.md` : VAD YAMNet Split, ECAPA-TDNN, AHC, parité STEP3 et limites.
- `docs/lots/LOT-5-ORCHESTRATOR.md` : serveur axum, contrat HTTP, isolation, séquence, bascule contrôlée et limites.
- `docs/lots/LOT-6-STEP1.md` : extraction ZIP/RAR/TAR, assainissement, normalisation vidéo 1920×1080 (D-088) et limites STEP1.
- `docs/lots/LOT-7-INTEGRATION.md` : séquence réelle STEP2 → STEP8, parité STEP5/6 et bascule contrôlée 5003/5004 (historique, D-086).
- `docs/lots/LOT-8-INGESTION.md` : moniteur webhook, historique, téléchargement reprenable et migration.
- `docs/exploitation/SYNC-BACKENDS.md` : document historique de la synchronisation Python ↔ Rust (procédure obsolète depuis D-086).
- `docs/validation/VALIDATION-STEP1-8.md` : séquence complète STEP1 → STEP8 sur `1720 Camille.zip`, isolation et contrôles d'intégrité.
- `docs/exploitation/SWITCH-PUBLIC.md` : exploitation locale Rust et reverse proxy éventuel ; l'archive legacy n'est plus un rollback actif (D-086).
- `docs/lots/STEP2-WINDOWS.md` : protocole optionnel de validation STEP2 CUDA sous Windows (cible Linux en production).
- `docs/exploitation/RETENTION.md` : rétention des données Rust (le workflow Python legacy est archivé, D-086).
- `docs/validation/audits/2026-10-24-audit-backend-rust.md` : audit backend (architecture, concurrence, sécurité, contrats), constats P0/P1/P2, audit croisé Gemini Web et plan de remédiation.
- `docs/validation/audits/2026-11-16-audit-backend-rust.md` : audit backend (SSRF, SQLite/Tokio, durabilité I/O, isolation `paths.base`) ; constats P1 (D-070) et P2/P3 (D-071) remédiés.
- `docs/validation/audits/2026-11-16-audit-frontend-rust.md` : audit frontend zéro-build (XSS, monitoring, AppState, CSS, Worker, ARIA) ; constats AUD-FE-01 → AUD-FE-12 clos (D-074 → D-079).
- `docs/etudes/ETUDE-CORPUS4-POST-STEP8.md`, `SPEC-RUST-CORPUS4-POST-STEP8.md` et `SHADOW-RUN-CORPUS4.md` : étude, spécification et shadow run Corpus 4 (1 203 projets) ; garde-fous activés en production (D-082, D-083).
- `assets/web/README.md` : interface web Vuexy v10.11.1 et écarts documentés avec le legacy (`D-084`, `D-085`).
- `docs/decisions/DECISION-ABANDON-TAURI.md` : décision D-028, motifs de l'abandon du client desktop Tauri et procédure de restauration.
- `docs/etudes/ETUDE-STEP9-AGENTIQUE.md` : étude d'opportunité et de faisabilité du post-STEP8 (recadrage 9:16, nettoyage, habillage, rendu), confrontation des scénarios déterministe, QA agentique et co-monteur.
- `docs/etudes/SPIKE-STEP9-PROTOCOLE.md` : protocole de spike isolé, corpus 298/300 puis 19 paires / 32 vidéos, métriques, critères d'acceptation et d'arrêt.
- `parity/README.md` : corpus, commandes et sécurité du harnais.
- `parity/BASELINE.md` : mesures de référence.
- `parity/DRIFT.md` : écarts de comportement à ne pas reproduire.

## Lanceurs locaux

Le raccourci Rust `~/Bureau/Rust_Workflow.desktop` appelle
`scripts/start-rust.sh` : vérification, démarrage sur 5019, ouverture de
Firefox et suivi des logs. Ctrl+C ou fermeture du terminal arrête le serveur ;
GNOME Terminal demande confirmation avant de fermer la fenêtre
(`org.gnome.Terminal.Legacy.Settings confirm-close`). Le serveur tournant sous
`setsid`, c'est le lanceur qui l'arrête sur SIGINT/SIGTERM/SIGHUP
(`scripts/switch-rust.sh stop`).
Les secrets sont générés au premier lancement dans `config/launcher.env`
(non versionné, `chmod 600`).

Le client desktop Tauri et son paquet `workflow-manager` ont été retirés
(D-028) ; le serveur reste headless et s'utilise via `start-rust.sh` ou
`switch-rust.sh`. Pour utiliser `switch-rust.sh` manuellement :

```sh
set -a; source config/launcher.env; set +a
./scripts/switch-rust.sh status
```

Rust est le seul backend depuis l'archivage du legacy Python (D-086) :

- `scripts/start-rust.sh` démarre directement le serveur sur 5019, sans
  synchronisation d'état ni sonde sur un autre port ;
- aucun backend secondaire ne tourne en parallèle ; le rollback éventuel passe
  par l'extraction de `/home/kidpixel/workflow_mediapipe.zip`, hors production ;
- les projets, téléchargements, journaux et archives vivent sous `runtime/`.

## CLI

```sh
cargo run -p workflow-cli -- config check
cargo run -p workflow-cli -- config show
cargo run -p workflow-cli -- step2 detect \
  --input-dir path/to/docs \
  --force

cargo run --release -p workflow-cli -- step3 diarize \
  --config config/config.toml \
  --input-dir path/to/docs \
  --edgetpu /path/to/libedgetpu.so.1

cargo run --release -p workflow-cli -- step4 track \
  --config config/config.toml \
  --input-dir path/to/docs \
  --device tpu

cargo run -p workflow-cli -- step5 audio \
  --input path/to/audio.json \
  --output path/to/audio_reduced.json

cargo run -p workflow-cli -- step5 video \
  --input path/to/real_244.json \
  --output path/to/real_244_tracking.json \
  --audio path/to/real_244_audio.json

cargo run -p workflow-cli -- step6 build \
  --tracking path/to/real_244_tracking.json \
  --audio path/to/real_244_audio.json \
  --csv path/to/real_244.csv \
  --output path/to/real_244_ae.json

cargo run -p workflow-cli -- step7 finalize --dry-run
cargo run -p workflow-cli -- step7 finalize --no-delete \
  --work-dir /tmp/work --output-dir /tmp/out \
  --archives-dir /tmp/archives --logs-dir /tmp/logs

cargo run -p workflow-cli -- step8 run --dry-run
cargo run -p workflow-cli -- step8 run --folder /tmp/projet
cargo run -p workflow-cli -- step8 run --folder /tmp/projet --no-post
cargo run -p workflow-cli -- step7 finalize --direct --work-dir /tmp/projets
cargo run -p workflow-cli -- step8 run --direct --folder /tmp/projet
cargo run -p workflow-cli -- post run --folder /tmp/projet --direct
cargo run -p workflow-cli -- post run --project /tmp/projet/projets/video_9x16.ecproj --docs /tmp/projet/docs
cargo run -p workflow-cli -- post run --folder /tmp/projet --no-email
cargo run -p workflow-cli -- post run --folder /tmp/projet --no-mission-overlay

cargo run -p workflow-cli -- email list --lot 136
cargo run -p workflow-cli -- email show --lot 136
cargo run -p workflow-cli -- email sync --limit 50
cargo run -p workflow-cli -- email match --folder /tmp/projet --offline
cargo run -p workflow-cli -- email import --dir /home/kidpixel/render_signal_server-main/debug/mails

cargo run -p workflow-cli -- qa run \
  --video /tmp/projet/video_9x16.mp4 \
  --project /tmp/projet/projets/video_9x16.ecproj \
  --out /tmp/qa/video \
  --models /media/kidpixel/WORK/qa-poc/models \
  --onnxruntime /home/kidpixel/workflow-rs/vendor/libonnxruntime.so.1.23.2

cargo run -p workflow-cli -- step1 run --source-dir ~/Téléchargements
cargo run -p workflow-cli -- step1 normalize-only [--force]

cargo run -p workflow-cli -- history import \
  --from /chemin/vers/download_history.sqlite3
cargo run -p workflow-cli -- history audit
cargo run -p workflow-cli -- history stats
cargo run -p workflow-cli -- webhook probe --json
cargo run -p workflow-cli -- webhook probe --plan
cargo run -p workflow-cli -- download --url 'https://...' --output-dir /tmp/verification

cargo run -p workflow-cli -- retention plan
cargo run -p workflow-cli -- retention apply

cargo run --release -p workflow-server -- --config config/config.toml --check
cargo run --release -p workflow-server -- --config config/config.toml
./scripts/switch-rust.sh check   # avec WORKFLOW_SERVER_WORKER_TOKEN
./scripts/switch-rust.sh start
./scripts/switch-rust.sh stop

./scripts/validate-lot5.py       # parité batch STEP5/STEP6 sur copies
./scripts/validate-step1.py      # outil gelé : STEP1 Rust/Python (archive legacy extraite)
```

Sans `--output` audio, le fichier d'entrée est réécrit de façon atomique, comme
dans la production. Sans `--output` vidéo, la CLI écrit
`<stem>_tracking.json` (ou réécrit un fichier déjà nommé `_tracking.json`).
L'en-tête `fps` / `total_frames` est écrit avant `frames_analysis` ; une seconde
réduction conserve donc les métadonnées.

## Ingestion

Le moniteur est désactivé par défaut. Après import et audit de l'historique,
passer `webhook.enabled = true` dans `config/config.toml`. Le serveur refuse de
démarrer le moniteur si `download_history` est vide, ou si
`steps.step1.source_dir` diffère de `paths.downloads`.

Sur l'instance actuelle, il est actif (`enabled = true`). Rust est le seul
backend depuis l'archivage du legacy Python (D-086) ; `webhook.require_history`
protège toujours contre une base vide.

```sh
./target/release/workflow-cli history import \
  --from /chemin/vers/download_history.sqlite3   # base compatible (ex. archive extraite)
./target/release/workflow-cli history audit
./target/release/workflow-cli history stats
./target/release/workflow-cli webhook probe
```

`DRY_RUN_DOWNLOADS=true` (ou `webhook.dry_run = true`) marque les nouvelles URL
dans l'historique sans télécharger.

## Pont After Effects

```sh
cargo build --release -p workflow-bridge
./target/release/workflow-bridge \
  --manifest_path /tmp/ms_manifest.json \
  --output_path /tmp/ms_results.json
```

Le binaire traite `mode = "cuts"` (CSV de scènes) et les manifestes de tracking
(`layers`). Le format de sortie direct ou `{"error": ...}` est conservé ; le JSX
de production n'est pas modifié. La compilation Windows du pont et le
basculement du JSX sont abandonnés (D-022) : le panneau CEP continue d'appeler
Python.

## Parité

Le harnais est gelé (D-086) : les commandes ci-dessous supposent le dépôt
legacy extrait depuis `/home/kidpixel/workflow_mediapipe.zip` et son venv
`coral_env/bin/python` (Python 3.11 avec `tomllib` et `psutil`). Les preuves
restent dans `parity/README.md`, `parity/BASELINE.md` et `parity/DRIFT.md`.

```sh
$LEGACY/coral_env/bin/python tools/parity/parity.py verify --probe
$LEGACY/coral_env/bin/python tools/parity/parity.py run --case real_244_step6
$LEGACY/coral_env/bin/python tools/parity/parity.py run-all --tag synthetic
$LEGACY/coral_env/bin/python tools/parity/parity.py report
```

Les étapes réelles STEP2 à STEP6 des projets `244` et `245` sont identiques à la
production, ainsi que STEP5 et STEP6 de `249` et `250`. Le port Rust STEP2
reproduit les quatre CSV du corpus ; le processus complet prend 2,3–10,9 s
selon le cas, pour une VRAM pic de 2,1–2,2 GiB. Le port Rust STEP4 reproduit le
JSON complet de `face_pan`, `real_244` et `real_245` à `1e-6` près, avec les
mêmes IDs, bbox et champs de parole ; il mesure 44,2 s sur `real_244` et
41,0 s sur `real_245`. STEP5 et STEP6 prennent moins d'une seconde.

## Prérequis

- Rust 1.86 ou plus récent.
- `assets/models/` déjà peuplé sur la machine de référence (binaires ignorés par
  git). Pour un nouveau checkout, extraire `/home/kidpixel/workflow_mediapipe.zip`
  et lancer `WORKFLOW_LEGACY_ROOT=<dossier extrait> python3 scripts/import-models.py`
  (outil gelé, D-086).
- `libtensorflowlite_c.so`, produit par `scripts/build-tflite-c.sh`.
- `vendor/libonnxruntime.so.1.23.2` pour ECAPA STEP3 et en repli CPU de l'OCR A2 (en production, `a2_ocr_device = "cuda"` utilise le runtime GPU de `/mnt/venv_ext4/transnet_cv5_env/lib/python3.11/site-packages/onnxruntime/capi/libonnxruntime.so.1.23.2`, D-087).
- `libedgetpu.so.1` (paquet Coral) et un `/dev/apex_0` accessible. Sur la
  machine de référence, la bibliothèque est copiée dans
  `vendor/libedgetpu.so.1` (ignorée par git) et `config/config.toml` pointe
  dessus ; sinon, installer le paquet système ou passer `--edgetpu`.
- Les modèles STEP4 co-compilés et `detect_edgetpu.tflite` pour le chemin TPU ;
  les trois modèles CPU du même manifeste ne servent qu'aux tests
  `--device cpu`.
- ONNX Runtime 1.23 (CUDA) et `ffmpeg`/`ffprobe` dans le `PATH` pour STEP2.
  Le chemin de la bibliothèque ONNX Runtime se règle dans `config/config.toml`.

## Spike

```sh
cargo run -p workflow-tpu --bin workflow-tpu-spike -- \
  --model assets/models/step4/blazeface_front_quantized_edgetpu.tflite \
  --edgetpu /home/kidpixel/workflow-rs/vendor/libedgetpu.so.1 \
  --iterations 1000
```

Le binaire vérifie la signature `edgetpu-custom-op`, exécute l'inférence et
affiche les dimensions, la quantization, la latence et une empreinte des sorties.
