# Post-traitement A5/A6/A7 (`_assist.ecproj`)

**TL;DR** : Après chaque STEP8 réussi (ou via `workflow-cli post run`), le post-traitement analyse le projet brut `<stem>_9x16.ecproj` et publie un second projet `<stem>_9x16_assist.ecproj` sans jamais modifier le brut. Il couvre le letterbox (A1), les bandeaux bas (A2), les revues A3/A4/A5, le template SDM (A6), l'habillage mission email (A7) et les bypass directs.

## Pourquoi cette fiche existe

`docs/lots/LOT-9-POST-STEP8.md` concentre 905 lignes d'historique et de validations successives. Cette page résume uniquement le fonctionnement **actuel** en production (`config/config.toml`) ; les mesures détaillées restent dans `LOT-9`, `LOT-11` et `LOT-12*`.

## Invariants

- **Brut intact** : `<stem>_9x16.ecproj` n'est jamais modifié ; seul `<stem>_9x16_assist.ecproj` est écrit (copie exacte si aucune décision ne s'applique).
- **Artefacts structurés** : `post.json`, `review.json` et `audit.json` sont écrits sous `<docs>/post/<projet_assisté>/` ; l'ordre des clés JSON est contractuel (`mission` est ajouté après `summary` si des missions sont chargées).
- **Sidecar A7 (`schema: 2`)** : `<docs>/<stem>_mission.json` expose `requested`, `source` (`local_docs` ou `central_fallback`) et `known_absent` additifs (D-065, D-066).
- **Dégradation gracieuse** : un proxy email injoignable, lent ou vide ne casse jamais le pipeline.
- **Correspondance exacte** : les fichiers `docs/` sont résolus sur le nom exact `<stem><suffixe>` (`_ae.json`, `.csv`) sans repli par préfixe ; `Extrait 1` ne peut pas hériter de `Extrait 10.csv`.
- **Cohérence de durée** : les audits `duration_coherent` et `mission_tail` comparent `main_s = max(segment.end) + tail_s` à la durée de composition (pas la somme des durées de segments, qui produit de faux avertissements en cas de chevauchement).
- **Résilience du lot** : une panique dans un worker projet est convertie en échec local (`audit_verdict: "fail"`), le reste du lot continue et `POST_DONE` est toujours émis.
- **Lecture `.ecproj`** : `keys()` et `vec3()` acceptent les vecteurs/keyframes 2D (`[x, y]` complété par `z = 0`), la projection et les offsets parents utilisent `Scale` X et Y, et `null_parent` reflète le type réel du parent même sans groupe `Transform`.
- **Analyse média bornée et robuste** : `cropdetect` vérifie le code de sortie de `ffmpeg` (un échec devient une revue motivée, jamais `Ok(vec![])`) ; les scans de bandes et le détecteur natif vérifient les dimensions non nulles, drainent `stderr` et enregistrent `ffmpeg` dans `ChildGuard` (groupe de processus dédié). Pour A1, la fenêtre `cropdetect`/`native_letterbox` reste dans `[segment.start, segment.end]` : un segment plus court que 0,2 s passe directement en revue.
- **A2 structuré et borné (D-093)** : chaque décision A2 porte un `details.reason_code` additif stable ; le triage et les priors d'émission ne lisent plus le texte français. Un segment keyframé ou des échelles hétérogènes déclenchent la revue avant tout scan `band_candidates` (y compris le pré-calcul de l'overlap). Le décodage des 12 frames OCR s'effectue hors du `Mutex<A2OcrRuntime>` et le verrou matériel CUDA n'est conservé qu'après chargement complet des deux moteurs ; un échec libère le verrou avant le repli CPU.
- **Réglages validés** : `validate_common` exige `a1_margin` et `a2_margin` finis et ≥ 1, `a2_ocr_threads > 0`, `steps.default_timeout_s > 0` et `steps.step6.confidence_weight` fini dans `[0, 1]`.

## Les modules A1 à A7

| Module | Rôle actuel en production | Flags clés (`config/config.toml`) |
| --- | --- | --- |
| **A1** (letterbox noir) | `cropdetect` parallèles (`workers = 24`), marge `1.015` (D-056), **veto latéral** pillarbox `≥ round(32 × h / 1080)` (D-063, `details.lateral_min`), garde natif 950–990 px et prior `66 Minutes` (D-082/D-083) | `a1_margin = 1.015`, `a1_refine_native = false`, `a1_native_ambiguous_guard = true`, `a1_66m_prior = true` |
| **A2** (bannière basse) | Scan parallèle (`a2_band_threads = 64`), marge `1.05`, triage des revues (D-082/D-083), **gate OCR PP-OCRv6** sur CUDA avec repli CPU (D-051/D-055/D-087), registre spatial des logos source en pilote (D-052/D-062), priors d'émission `"Un Jour Un Doc"` (`review_banner_apply`) et `"Les Marseillais"` (`review_only`) | `a2_margin = 1.05`, `a2_review_triage = true`, `a2_ocr = true`, `a2_ocr_device = "cuda"`, `a2_ocr_threads = 8`, `a2_logo_prior = true`, `a2_mission_mask = false` |
| **A3 / A4 / A5** | Revue et rapport seulement : A3 candidats keyframes (filtre sous 250 px / 2 clés, D-056), A4 segments courts / flashes probables, A5 couverture source | `a1_defer_on_a3` et `a3_relaxed_gap` désactivés par défaut |
| **A6** (template SDM) | Applique le template SDM sur `template_prefixes` (`M6 - SDM - `, `SDM - `) ou mission unique du lot demandant exclusivement `sdm.png` (D-080, D-090) | `direct = true`, `mission_template = true` |
| **A7** (missions email) | Associe les logos de `email_proxy.php` (1080×1920 alpha strict, centre `[540, 960]`, échelle `100`), politique MOV explicite (`full_duration`, `end_card`, `tail_overlay`, `review`), repli banque centrale `assets/mission_overlays/` (D-066) et reprise si asset local corrompu (D-069), repli inter-lots `[-30 j, +1 j]` (D-083), départage par titre sur lots réutilisés (D-090) | `mission_overlay = true`, `mission_end_card_max_s = 5.0`, `a7_global_fallback = true` |

### Points sensibles à retenir

- **Détecteurs hors production** : Grounding DINO est cantonné au laboratoire (D-060) ; `a2_logo_detector` (YOLOX-Nano 416) reste `false` (annotation seule, jamais de décision).
- **Lots réutilisés (D-090)** : lorsque deux missions partagent le même numéro de lot, A7 et `SdmTemplateIndex` exigent une correspondance par titre de vidéo (avec fenêtre temporelle en filtre secondaire) ; sans match unique, la décision reste `review` (`ambiguous_lot`), jamais « la plus récente ».
- **`tail_overlay` (D-065)** : ne prolonge jamais la composition (`tail_s = 0`) et coupe l'audio du MOV ; `d > main + 1 ms` passe en `review` (`short_video_for_tail_overlay`), sans rognage silencieux.
- **Asset local corrompu (D-069)** : re-sonde la banque centrale ; si saine, insère en `central_fallback` avec `local_asset_corrupted_fallback_used`.
- **Sonde MOV et insertion A7** : `probe_mov` effectue une seule sonde `ffprobe` (vidéo, audio, durée) et partage `media::pix_fmt_has_alpha` avec overlay ; une end-card déjà présente (`skipped`) n'étend ni `comp.duration` ni `work_area`, et `next_id` tient compte des IDs d'items les plus élevés.

## Accélération parallèle et OCR CUDA (D-087)

Activée dans `config/config.toml` (défauts historiques conservés dans `PostConfig`) :

- `workers = 24` : `parallel_map` déterministe (réassemblage dans l'ordre d'entrée) pour `cropdetect` A1 et extraction OCR ;
- `a2_band_threads = 64` et `overlap_stages = true` : scan A2 préalable puis recouvrement A1/OCR ;
- `a2_ocr_device = "cuda"` (`a2_ocr_onnxruntime` vers le runtime GPU TransNet `python3.11`, `a2_ocr_cpu_onnxruntime` vers `vendor/libonnxruntime.so.1.23.2` en repli CPU) avec sessions `A2OcrRuntime` persistantes sur le lot ; l'initialisation ONNX Runtime et le préchargement CUDA passent par le `OnceLock` et le `dlopen` uniques de `vision/inference.rs` (aucun `LD_LIBRARY_PATH` modifié à chaud). Le runtime GPU, ses providers et les bibliothèques CUDA/cuDNN sont vérifiés (taille + SHA-256) contre `assets/models/native/manifest.toml` avant chargement (`docs/exploitation/DEPENDANCES-NATIVES.md`). Un échec du provider CUDA déclenche un repli CPU explicite qui libère le verrou matériel avant de recharger les deux sessions ; le détecteur OCR plafonne les boîtes retenues après filtrage `DET_MIN_SIZE` et la largeur CTC est bornée (`REC_MAX_WIDTH`) ;
- `project_concurrency = 1`.

## Bypass direct (SDM / LPHDF)

Avec `direct = true` et un profil vidéo 1920×1080 / 25 fps / H.264 :

- **`M6 - SDM - ` / `SDM - `** : saute STEP2–STEP6, génère brut + A6 sans panel ; le `.ecproj` brut référence la vidéo et `sdm.png` par chemins relatifs portables (`../docs/...`) et `ffprobe` retombe sur `format.duration` si la durée du flux manque ;
- **`W9 - LPHDF`** : saute STEP2–STEP6, archive le CSV seul, aucun `.ecproj` (ignoré par son nom même hors profil).

## Commandes

```sh
# Post-traitement seul sur un dossier projet
./target/release/workflow-cli post run --folder /tmp/projet

# Rapport seul, sans publier `_assist.ecproj`, sans proxy email
./target/release/workflow-cli post run --folder /tmp/projet --no-email --report-only

# Résolution/audit A7 sans insertion des calques
./target/release/workflow-cli post run --folder /tmp/projet --no-mission-overlay

# Diagnostic / audit des missions email
./target/release/workflow-cli email list --lot 136
./target/release/workflow-cli email match --folder /tmp/projet --offline
```

## Références

- Code : `crates/workflow-steps/src/post/`, `crates/workflow-steps/src/template.rs`, `crates/workflow-core/src/mission.rs`
- Bilans détaillés et mesures : `docs/lots/LOT-9-POST-STEP8.md`, `docs/lots/LOT-11-A1-VETO-LATERAL.md`, `docs/lots/LOT-12-A7-MISSIONS.md`, `docs/lots/LOT-12.1-PARSEUR-ALIAS-TAIL.md`, `docs/lots/LOT-12.2-BANQUE-CENTRALE.md`, `docs/lots/LOT-12.3-BENCHMARK-QA-MOV.md`
- Contrat API email : `docs/architecture/CONTRAT-EMAIL-PROXY.md`
- Décisions : D-051, D-055, D-056, D-058, D-060, D-062, D-063, D-064–D-069, D-080, D-082, D-083, D-087, D-090, D-093
