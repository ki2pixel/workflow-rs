# Lot 10 — contrôle qualité read-only après export humain

> **Bilan de lot figé.** Pour le fonctionnement courant, voir `docs/pipeline/10-qa.md`.

> Statut : module Rust v1 démarré le 2026-10-30. Stage 0 déterministe,
> Stage 1 OCR PP-OCRv6 (sous-titres et logos), visage YuNet et vérificateur
> visuel DINOv2 actif par défaut, agrégation intégrés. Le contrôle logos
> s'appuie sur le masque des overlays `.ecproj`.
> Décision : scénario B de `docs/etudes/Architecture_QA_Vidéo_Locale.md`.
> Passage en production le 2026-11-02 : auto-approbation conditionnelle et
> DINOv2 en opt-out (D-049).
> Depuis D-064 : sidecar `<stem>_mission.json`, contrôle `mission_overlays`.
> Depuis D-067 : masque des habillages MOV, schéma `1.5.0` et cache version 12.
> Code : `crates/workflow-steps/src/qa/`, commande `workflow-cli qa run`.

## Problème

STEP8 produit un `.ecproj` brut, A5/A6 un projet `_assist` et un `audit.json`.
Il reste un contrôle **après export humain** : vérifier que le MP4 final
respecte les specs, ne contient pas de noir/gel anormal, que le template A6
est présent, et — à terme — qu'aucun sous-titre, visage coupé ou logo
résiduel n'a été oublié.

Ce contrôle est **read-only**. Il ne modifie ni le `.ecproj`, ni le MP4, ni
`docs/`. Il écrit uniquement `qa.json` sous un répertoire `--out` explicite.

## Invariants

- `qa.json` est distinct de l'`audit.json` de A5/A6. Il ne le remplace ni ne
  l'écrase.
- Aucune écriture dans le corpus, `runtime/` ou `/mnt/cache`.
- Pas de fallback Python : le module Rust est autonome pour Stage 0, l'OCR et
  le visage.
- `auto_approve_eligible` n'est **vrai** que pour un `pass` complet, avec
  `project_readable`, `subtitle_ocr`, `logo_residual` et `face_cut`
  réellement exécutés. Si DINOv2 est actif, un éventuel check
  `logo_visual` doit être `pass` ou `info` (un `not_applicable` bloque). Un
  `review`, un `fail` ou un contrôle requis `not_applicable` laisse le champ
  faux avec un motif.
- Un modèle ou un projet absent produit `not_applicable`, pas un échec
  global ; l'auto-approbation est alors refusée.
- Les écritures JSON utilisent temporaire voisin + `rename`
  (`workflow_core::fsutil::write_atomic`).

## Pipeline v1

1. **Stage 0 — conformité**
   - specs ffprobe : 1080×1920, 25 fps, H.264, AAC ; bitrate 9–11,5 Mbit/s
     en information seulement ;
   - durée MP4 vs durée composition `.ecproj` (tolérance 1 s) ;
   - présence du template A6 (`sdm.png`) pour les projets préfixés
     `M6 - SDM - ` ou `SDM - ` (`template_prefixes`) ;
   - structure de timeline : segments, segments courts, couverture ;
   - noir/gel : `ffmpeg blackdetect` + `freezedetect`, stockés en preuves.
2. **Stage 1 — OCR** : PP-OCRv6 det/rec sur ONNX Runtime CPU, uniquement sur
   la bande basse (25 % inférieurs). La détection DB renvoie des lignes de
   texte, la reconnaissance CTC donne texte et score, puis des filtres
   géométriques écartent logos, cartons et textes de scène. Un sous-titre
   n'est retenu qu'après trois échantillons consécutifs à hauteur stable.
3. **Stage 1 — logos** : OCR de la bande haute (32 % supérieurs) sur douze
   frames uniformes, puis persistance ≥ 50 %. Les zones alpha des PNG
   d'overlay déclarés dans le `.ecproj` sont masquées par intervalle ; un
   texte persistant hors masque devient un candidat `logo_residual`.
   DINOv2 est actif par défaut (`--no-logo-visual` pour l'opt-out) : un
   second étage note toutes les boîtes OCR géométriquement valides, y compris
   celles dont le texte est trop court ou peu sûr, et complète les findings
   texte sans les remplacer.
4. **Stage 1 — visage** : YuNet ONNX Runtime CPU sur les mêmes instants. Le
   détecteur tourne sur la frame et sur une version étendue de 15 % de chaque
   côté ; les deux jeux de boîtes sont fusionnés. Seuls les visages dont un
   landmark (yeux, nez, bouche) approche un bord gauche/droit sont retenus,
   après trois échantillons consécutifs. Un gros plan de profil qui coupe la
   nuque ou le menton sans couper les landmarks reste valide.
5. **Stage 2 — agrégation** : un `fail` de check ou un défaut objectif
   (`spec_mismatch`, `template_logo_missing`) bloque ; tout autre finding ou
   check `review` demande une revue ; `info` et `not_applicable` ne dégradent
   pas le statut. L'agrégation calcule aussi `auto_approve_eligible` : vrai
   seulement pour un `pass` complet avec les contrôles requis exécutés.
6. **Preuves** : hash SHA-256 de l'export, puis une frame WebP par finding
   sous `<out>/evidence/`, à mi-intervalle ou 250 ms après le début.
7. **Rapport** : `qa.json` avec specs, hash, méta projet, checks, findings,
   preuves Stage 0, preuves OCR, logos et visage, statut global et métriques.

Les sous-titres et les logos partagent le même thread et les mêmes sessions
ONNX ; le visage tourne dans un second thread. Le temps total est donc proche
de `Stage 0 + max(OCR + logos, visage)` plutôt que de la somme.

## Seuils Stage 0

| Signal | Seuil finding | Justification |
| --- | ---: | --- |
| Noir | ≥ 3,0 s | les fondus de 1,5–2,2 s sont normaux |
| Gel | ≥ 5,0 s | les photos fixes et ralentis de 3,4 s sont normaux |
| Segment court | < 0,08 s | les flash-cuts de 0,24 s sont normaux |
| Couverture timeline | > 5 s | les cartons de fin de 3 s sont normaux |

Les intervalles noir/gel sont conservés dans `stage0_evidence` même quand ils
ne déclenchent pas de finding.

## Stage 1 OCR

| Paramètre | Valeur |
| --- | --- |
| Détection | `PP-OCRv6_det_small.onnx` (9,5 Mo) |
| Reconnaissance | `PP-OCRv6_rec_small.onnx` (21,2 Mo) |
| Licence | Apache-2.0 (RapidOCR / PaddleOCR) |
| Runtime | ONNX Runtime CPU via `ort` |
| Bande lue | 75 % à 98,5 % de la hauteur |
| Entrée détection | côté court 480 px, dimensions alignées sur 32, BGR 0–255 |
| Post-traitement DB | seuil 0,30, dilation 2×2, composantes 8-connexes, score ≥ 0,50, unclip 1,6 |
| Entrée reconnaissance | hauteur 48 px, lots de 6, CTC blank à l'index 0 |
| Score de reconnaissance | ≥ 0,55 |
| Texte | ≥ 2 caractères |
| Boîte | hauteur 24–140 px, largeur ≥ 40 px et ≤ 95 % du cadre |
| Forme | aspect ≥ 2,0, aire ≤ 15 % du cadre |
| Position | centre x dans 12–88 %, haut ≥ 76 %, bas ≤ 98,5 % |
| Agrégation | 3 échantillons consécutifs, dérive verticale ≤ 4 % |
| Sévérité | `medium` à 3 échantillons, `high` à partir de 4 |

Deux écarts au PoC sont assumés :

- **boîtes axis-aligned** : les sous-titres broadcast sont horizontaux. Cela
  évite d'embarquer un offsetter de polygones (pyclipper) et un calcul de
  rectangle minimal tourné. Les filtres du PoC utilisaient déjà la bbox
  axis-aligned des quatre points.
- **côté court 480 px** au lieu des 736 px par défaut de RapidOCR. La bande
  d'un export 1080×1920 fait 480 px de haut : la détection tourne à
  l'échelle native, sans suréchantillonnage 1,8×. Les 12 sous-titres
  synthétiques restent détectés avec les mêmes textes et des scores
  équivalents ; le corpus GOOD reste à 0 finding.

La liste des caractères est lue dans les métadonnées ONNX du modèle de
reconnaissance (`character`) : aucun fichier de dictionnaire externe n'est
nécessaire. Le classifieur d'orientation 180° de RapidOCR n'est pas utilisé :
les sous-titres sont horizontaux et la détection DB ne produit pas de
quadrilatères retournés sur ce corpus.

## Stage 1 logos

| Paramètre | Valeur |
| --- | --- |
| Modèles | PP-OCRv6 det/rec, mêmes que les sous-titres |
| Licence | Apache-2.0 (RapidOCR / PaddleOCR) |
| Bande lue | 0–32 % de la hauteur |
| Échantillons | 12 frames uniformes sur la durée |
| Score | ≥ 0,50 |
| Texte | ≥ 2 caractères |
| Boîte | hauteur 18–180 px, largeur ≥ 30 px, aspect ≥ 1,2 |
| Persistance | ≥ 50 % des échantillons, clé alphanumérique minuscule |
| Seuil alpha du masque | > 8 pour la boîte, ≥ 200 pour compter un pixel opaque |
| Recouvrement | détection écartée si ≥ 50 % de sa surface est dans un overlay actif |
| Sévérité | `low` à 50–79 %, `medium` à partir de 80 % |

Le masque lit les calques image du `.ecproj` (`png`, `jpg`, `jpeg`, `webp`) et,
depuis D-067, les calques vidéo `.mov` porteurs d'alpha. Il résout l'asset dans
`docs/` à côté de `projets/` et applique les transformations statiques (ancre,
position, échelle). Le projet est canonicalisé : un lien symbolique ne casse
pas la résolution. Un calque animé, pivoté, sans asset ou sans canal alpha est
listé dans `overlays_skipped` (une image opaque masquerait la frame entière) ;
si aucun overlay n'est exploitable, le contrôle passe `not_applicable` au lieu
de produire des faux positifs. Sans `.ecproj`, il est aussi `not_applicable` :
un OCR de bande haute seul confond logo de chaîne et habillage éditorial.

Pour un MOV, 12 à 24 frames sont échantillonnées entre le début et la fin du
calque via `ffmpeg` rawvideo RGBA. Les boîtes alpha proches de la médiane
(IoU ≥ 0,70) sont fusionnées ; au moins 75 % des frames visibles doivent être
stables, sinon le MOV est ignoré avec un warning non bloquant. La fenêtre de
lecture est ramenée au temps source (un end-card de 3 s placé à 44 s est lu
sur 0–3 s). La région publiée porte `kind: "mov"` ; les images conservent
`kind: "image"`. Un ancien `qa.json` sans `kind` se relit comme `image`.

### Vérificateur visuel DINOv2 (actif par défaut)

DINOv2 est actif par défaut ; `--no-logo-visual` est l'opt-out explicite. Ce
second étage ne remplace pas l'OCR : il note les candidats OCR que le texte
rejette ou lit mal. Le modèle est DINOv2 ViT-S/14
quantifié (24,4 Mo, Apache-2.0), exécuté en ONNX Runtime CPU. Le probe
logistique (384 poids, biais, seuil) est versionné dans
`assets/models/qa/dinov2_logo_probe.json` ; le binaire se télécharge à part
(`assets/models/qa/manifest.toml`).

| Paramètre | Valeur |
| --- | --- |
| Modèle | `dinov2_vits14_quantized.onnx` |
| Entrée | crop RGB, pad carré, resize bicubique 256×256, crop 224×224 |
| Normalisation | ImageNet (moyenne/écart types) |
| Score | sigmoïde(`w·CLS` normalisé L2 + biais) |
| Seuil | 0,50 |
| Persistance | ≥ 3 des 12 échantillons |
| Boîte | hauteur 18–220 px, largeur ≥ 30 px, aspect ≥ 1,2 |
| Exclusion | masque overlay ≥ 50 %, comme le texte |
| Déduplication | un finding visuel qui recoupe un finding texte est ignoré |
| Sévérité | `low` à 3–9 échantillons, `medium` à partir de 10 |

Le plafond de 220 px est propre au vérificateur : le contrôle texte garde
18–180 px, mais le logo Les 100 à l'échelle 1,0 produit une boîte OCR de
204 px de haut. Les boîtes pleine frame (613 px) restent exclues.

### Registre spatial des logos source (D-052, phases A/B/C, 2026-11-08)

`--source-logo` ajoute un check `source_logo`, sans finding. Il exige un
`.ecproj` et le catalogue `assets/models/qa/source_logos.toml` (ou
`--source-logo-catalog`). Le catalogue contient 30 émissions, 21 clean feeds,
9 émissions sans logo et deux zones génériques ; les crops RGBA restent
externes. La 30ᵉ émission est *Les Reines de la Route* (6ter, `bottom_left`).
La source est résolue par nom de fichier exact puis par alias, et un clean
feed déclaré n'hérite jamais d'un prior. La bbox du logo est
projetée par les transformations du `.ecproj` (keyframes interpolés,
rotation ou parent animé/redimensionné refusé).

Statuts : `pass` si le logo est hors cadre ou si la source est inconnue ;
`info` si une partie ≥ 15 % et ≥ 400 px² du logo projeté reste dans la
composition. Une observation couverte par un overlay déclaré est écartée
avant ce calcul : le masque prime sur le prior. Un catalogue demandé mais
introuvable donne `not_applicable` et interdit l'auto-approbation, comme un
modèle requis absent. Le cache passe en version **9** et inclut le hash du
catalogue, le flag visuel et le contenu des crops référencés quand la
confirmation visuelle est active.

**Phase C — confirmation locale.** `--source-logo-visual` (impliqué par
`--source-logo-references`) compare jusqu'à 6 instants de l'export au crop
RGBA de référence : NCC couleur sur le masque alpha + NCC des contours, avec
toutes les variantes de l'émission. Un échantillon est fort si couleur
≥ 0,45, contours ≥ 0,10 et score combiné ≥ 0,50 ; il faut au moins deux
échantillons forts pour « confirmé ». `--source-logo-references` accepte le
dossier `emissions` ou son parent `references_logos`. Si le format de
l'export diffère de la composition (rush 16:9 contre comp 9:16), la
comparaison est explicitement abandonnée. Pour une source inconnue, la
stabilité temporelle des zones génériques (écart-type ≤ 12/255, ≥ 5 % de
pixels stables, contours persistants ≥ 0,8 % et densité ≥ 4 %) produit un
`info` « logo possible non identifié ». Aucun `review`, aucun recadrage.

Validation phase C : frame de référence 66 Minutes → NCC 0,97 (3/3) ;
export 9:16 synthétique UJUD avec transformation réelle → NCC 0,96 (3/3) ;
quatre rendus H.264 1080×1920 construits depuis les rushes de production et
les transformations réelles des projets (`54` à 148,68 s, `58` à 49,16 s,
`40 ABHARTACH` à 8,36 s, `40 FOOTBALLEUR` à 45,64 s) → NCC 0,95 / 0,94 /
0,64 / 0,58, 3/3 à chaque fois ; le même rendu UJUD évalué avec le prior
66 Minutes reste non confirmé (0,07) ; image statique inconnue → zone
générique stable à 100 % (contours 19,6 %). Sur les 35 exports GOOD
appariés : 25 `pass`, 10 `info`, **0 nouveau finding**, aucune zone
générique stable sur les sources inconnues. Un balayage exhaustif de six
des dix exports `info` (UJUD ×4, 66M ×2) à 1 i/s ne trouve aucune frame
au-dessus de 0,50 (meilleur 0,38 sur une bande de 24 px) : pour ces six
exports, l'échantillonnage n'est pas la cause. Les quatre autres `info` (270
Gulli, 3 W9 LAA9) n'ont pas été balayés à 1 i/s.

Ces `info` ne disent pas que le logo manque dans le rush : la vérification
manuelle des rushes UJUD et 66M le montre présent sur toute la durée. Le
check compare l'export final au crop du logo **source** à la position
projetée ; le logo social est ajouté manuellement en overlay, donc cette
zone peut ne pas contenir le logo source. Un `info` « logo non confirmé
visuellement » signifie « logo source non retrouvé à cette position dans
l'export analysé », pas « logo absent du rush » ni « export sans logo ». Le
check ne valide pas l'overlay manuel.

Validation phase A/B : `54`/`58` inchangés (`apply` 200,8 % / 210,0 %),
`40` reste `review` avec la bannière réelle à 91,7 % et un scale proposé de
218,2 %, `sub_fast` toujours vétoé. Deux exports GOOD (`286`, `298`)
conservent un écart de durée MP4/comp de 3 s lié à l'appariement, sans
rapport avec le registre. Le check ne remplace pas le contrôle logos de
bande haute : il documente le logo de programme dans la source.

## Stage 1 visage

| Paramètre | Valeur |
| --- | --- |
| Modèle | `face_detection_yunet_2023mar.onnx` |
| Licence | MIT (OpenCV Zoo) |
| Taille | 0,23 Mo |
| Runtime | ONNX Runtime CPU via `ort` |
| Entrée | letterbox 640×640, valeurs 0–255, BGR |
| Score | ≥ 0,60 |
| NMS | IoU 0,30 |
| Padding | 15 % de chaque côté, bord répliqué |
| Taille minimale | 8 % de la largeur et de la hauteur |
| Marge de bord | 3 % de la largeur |
| Agrégation | 3 échantillons consécutifs |
| Sévérité | `medium` à 3 échantillons, `high` à partir de 4 |

Le padding est indispensable : sans lui, un visage dont l'œil sort du cadre
n'est pas détecté. Une détection padded qui recoupe une détection originale
est ignorée, sauf si elle révèle un landmark hors cadre — c'est précisément
le cas que le padding doit rattraper.

## CLI

```sh
workflow-cli qa run \
  --video "/media/.../300 Camille_GOOD/UJUD - JOSEPH_9x16.mp4" \
  --project "/media/.../300 Camille_GOOD/projets/UJUD - JOSEPH_9x16.ecproj" \
  --out "/media/kidpixel/WORK/qa-poc/reports/rust-qa/300-joseph" \
  --models "/media/kidpixel/WORK/qa-poc/models" \
  --onnxruntime "/home/kidpixel/workflow_mediapipe/coral_env/lib/python3.11/site-packages/onnxruntime/capi/libonnxruntime.so.1.23.2" \
  --per-segment 1 \
  --video-id "300_UJUD - JOSEPH" \
  --folder-id 300 \
  --split dev
```

`--project` est optionnel : sans lui, `project_readable` est
`not_applicable` et l'échantillonnage retombe sur des fenêtres de 5 s.
`--models` est optionnel : sans lui, `subtitle_ocr`, `logo_residual` et
`face_cut` sont `not_applicable`. `--no-ocr`, `--no-logo` et `--no-face`
désactivent explicitement un contrôle. `--no-logo-visual` désactive DINOv2 ;
sans les fichiers `dinov2_vits14_quantized.onnx` et
`dinov2_logo_probe.json` dans `--models`, le check `logo_visual` est
`not_applicable`, le contrôle texte continue et l'auto-approbation est
refusée. L'ancien `--logo-visual` reste accepté en alias caché, sans effet
puisque DINOv2 est actif par défaut. `--source-logo` active l'annotation du
registre spatial des logos source (D-052) : check `source_logo` `pass`/`info`,
projet `.ecproj` et catalogue requis ; `--source-logo-catalog` fixe un
catalogue explicite, sinon `<models>/qa/source_logos.toml` est utilisé.
`--source-logo-visual` ajoute la confirmation NCC/contours et la stabilité
des zones génériques ; `--source-logo-references` fixe la racine externe des
crops et implique le mode visuel. `--per-segment` accepte 1 ou 3.
`--no-evidence` n'écrit pas les
frames WebP ; `--no-cache` force le recalcul en mode lot. `--docs` est accepté pour le contrat futur mais non utilisé en
v1. `--ffmpeg` et `--ffprobe` surchargent la configuration
`steps.step8.post`. `--intra-threads` borne les threads intra-op ONNX par
session.

Le binaire sort en code 1 si `overall_status = fail`, 0 sinon.

### Mode lot

`--folder` remplace `--video` : les `.mp4` de la racine du dossier sont
traités en lot, avec le projet `projets/<stem>.ecproj` quand il existe.
`--out` devient la racine du lot ; chaque export écrit
`<out>/<slug>/qa.json` et le lot écrit `<out>/summary.json`.
`--workers` (défaut 4) fixe le nombre d'exports traités en parallèle,
`--limit` borne le lot pour un essai, et `--intra-threads` est calculé par
défaut pour ne pas sursouscrire les cœurs (deux sessions ONNX par worker).
Un export en erreur n'interrompt pas le lot : il est marqué `error` dans le
résumé, et le CLI sort en code 1 si le lot contient un `fail` ou une erreur.

Par défaut, `<out>/<slug>/qa.json` est réutilisé si son `cache_key` correspond
toujours à l'export, au projet, aux modèles et aux options qui changent le
résultat (`per_segment`, OCR, visage, preuves, seuils Stage 0). Le hit est
quasi instantané (0,23 s pour 2 exports mesurés) et marqué `cached: true` dans
le résumé ; `--no-cache` force le recalcul. Un contenu modifié, un modèle
différent ou une option changée invalide l'empreinte. Le cache vit sous
`--out` : aucun état global, aucun TTL.

```sh
workflow-cli qa run \
  --folder "/media/kidpixel/WORK/Backup/CLIENTS/Média Solution/Corpus_Exemple/187 Camille_GOOD" \
  --out "/media/kidpixel/WORK/qa-poc/reports/rust-batch/187" \
  --models "/media/kidpixel/WORK/qa-poc/models" \
  --onnxruntime "/home/kidpixel/workflow_mediapipe/coral_env/lib/python3.11/site-packages/onnxruntime/capi/libonnxruntime.so.1.23.2" \
  --workers 4
```

`summary.json` contient `schema` (2), `generated_at`, `folder`, `workers`,
`intra_threads`, `videos`, `counts` (`pass`, `info`, `review`, `fail`,
`not_applicable`, `error`), `findings_total`, `auto_approve_eligible` et
`items` (identifiants, chemins, statut, nombre de findings,
`auto_approve_eligible`, latence, `cached`, `export_sha256`, `qa_path` ou
`error`).

## Schéma `qa.json`

Champs principaux : `schema_version` (1.5.0), `generated_at`, `video_id`,
`folder_id`, `split`, `video`, `export_sha256`, `project`, `specs`,
`project_meta`,
`project_structure`, `checks`, `findings`, `stage0_evidence`,
`stage1_ocr_evidence`, `stage1_logo_evidence`,
`stage1_logo_visual_evidence` (si DINOv2 est actif), `stage1_face_evidence`
(si le contrôle tourne), `overall_status`, `auto_approve_eligible`,
`auto_approve_reason`,
`models_provenance`, `execution_metrics.timings_ms`.

`export_sha256` est le SHA-256 du MP4 contrôlé. `cache_key` est l'empreinte
des entrées qui ont produit le rapport ; vide dans les rapports antérieurs au
cache. Chaque finding peut porter
`evidence_frame`, chemin relatif au répertoire `--out` (par exemple
`evidence/001_face_cut_7.50.webp`). `timings_ms.evidence_ms` mesure
l'extraction des preuves ; un échec ffmpeg laisse le finding sans preuve et
n'invalide pas le rapport.

`stage1_ocr_evidence` contient les deux modèles, le nombre d'échantillons,
`samples_with_text`, `detections_total`, `findings_total` (sous-titres),
`fixed_overlays_total` (bandeaux fixes), `frame_errors`, `per_segment`, le
score minimal et le début de la bande. `timings_ms` ajoute
`stage1_ocr_ms` ; `models_provenance.ocr_det` porte le SHA-256 de la
détection et `models_provenance.ocr_rec` celui de la reconnaissance.

Depuis le schéma 1.4.0 (D-064), le QA découvre automatiquement
`<docs>/<stem>_mission.json` à côté du projet ou de l'export et ajoute le
check `mission_overlays`. Il vérifie les assets manquants, le cas
`Pas de logo`, les calques ajoutés par A7 et les calques déjà présents
(déduplication A6), avec une tolérance temporelle de 41 ms. Le sidecar entre
dans l'empreinte du cache (version 11) : une modification de mission invalide
le `qa.json` en cache.

Depuis le schéma 1.5.0 (D-067), le masque couvre aussi les calques `.mov`
alpha ; le cache QA passe en version 12 et les régions MOV portent
`kind: "mov"`. Un MOV instable est ignoré sans bloquer le rapport.

Depuis le schéma 1.3.0, l'agrégation OCR regroupe les détections par **boîte
stable**, et non plus par moyenne de tous les blocs de l'échantillon. Un
cluster devient un finding à partir de trois échantillons si sa dérive
verticale reste sous 4 % de la hauteur. Il est classé `fixed_overlay` quand
la persistance atteint 60 % et que le texte normalisé dominant couvre 80 %
du cluster ; sinon il est classé `subtitle_burned_in` (texte changeant). Le
texte n'entre pas dans la clé de regroupement : deux sous-titres successifs
partagent la même boîte et doivent rester dans le même cluster pour que leur
dominance basse les classe en sous-titre. Un `fixed_overlay` produit un
check `fixed_overlay = review` et laisse `subtitle_ocr = pass` ; tout finding
interdit l'auto-approbation.

`stage1_logo_evidence` contient les deux modèles, 12 échantillons,
`samples_with_text`, `detections_total`, `masked_total`, `findings_total`,
`frame_errors`, `persistence_min`, `top_end`, `overlays_total`, la liste
`overlays` (nom, intervalle, bbox dans la composition, pixels opaques) et
`overlays_skipped`. Chaque région porte `name`, `layer_id`, `start_s`,
`end_s`, `bbox_xywh`, `opaque_pixels` et `kind` (`image` ou `mov`).
`timings_ms` ajoute `stage1_logo_ms`.

`stage1_logo_visual_evidence` contient le modèle DINOv2, `samples_total`,
`candidates_total`, `candidates_scored`, `detections_total`, `findings_total`,
`threshold`, `persistence_min`, `top_end`, `frame_errors` et `timing_ms`.
Le `findings_total` de `stage1_logo_evidence` reste limité aux findings texte ;
celui du vérificateur visuel compte les findings DINOv2.
`timings_ms.stage1_logo_visual_ms` est un sous-ensemble de
`stage1_logo_ms`. `models_provenance.embedding` porte le SHA-256 et la licence
du modèle DINOv2. Les findings visuels utilisent
`detected_by_stage = stage1_dinov2_top` et `bbox_xywh` ; `notes` contient la
persistance, le score moyen, le seuil et le texte OCR brut s'il existe.

`stage1_face_evidence` contient le modèle, le nombre d'échantillons, les
compteurs `samples_with_face`, `samples_with_cut`, `frame_errors`, et les
paramètres (`per_segment`, score, NMS, padding). `timings_ms` ajoute
`stage1_face_ms` et `models_provenance.face` porte le SHA-256 et la licence.

Les findings Stage 0 utilisent `timecode_start_sec` / `timecode_end_sec`,
`severity`, `confidence`, `detected_by_stage` et `notes`. Les findings OCR
utilisent `detected_by_stage = stage1_ppocr_bottom` et résument dans `notes`
les textes lus, les segments, la dominance du texte dominant, le score moyen
et le centre vertical ; les findings portent aussi `bbox_xywh` (union des
boîtes du cluster). Les findings visage ajoutent `bbox_xywh` et
`detected_by_stage = stage1_yunet_face`. Les findings logo texte ajoutent
`bbox_xywh` et `detected_by_stage = stage1_ppocr_top` ; `notes` contient le
texte, la persistance et le score moyen. Les findings visuels utilisent
`detected_by_stage = stage1_dinov2_top`, avec le score DINOv2 et le seuil. Le
schéma sera figé après la galerie labellisée. Le cache QA passe en version 5
pour invalider les rapports antérieurs au changement de sémantique de
`stage1_logo_evidence.findings_total`.

## Validation

### Stage 0

- 35 exports évaluables, 35 `pass`, 0 finding.
- Comparaison avec le Stage 0 Python : **0 écart** de statut, de nombre de
  findings et de statut des checks.
- Temps médian 12,3 s et max 21,8 s par export en release, sur 73,5 min de
  corpus.
- 295 : `template_a6 = pass` (`sdm.png` détecté).
- 298 : `pass` avec `freeze_frames = info` et `timeline_coverage = info`,
  comme le PoC Python.
- 179 sans projet : `project_readable = not_applicable`, `pass`.

### Stage 1 OCR

- 35 exports, 1 124 échantillons, 9 avec texte, 12 détections isolées,
  **0 épisode de 3 échantillons consécutifs**, donc 0 finding.
- **0 faux positif** sur les 35 GOOD. Le PoC Python, avec 3 échantillons par
  segment, trouvait 16 détections isolées sur les mêmes exports, également
  sans finding.
- Synthétiques : 12/12 sous-titres détectés (`center`, `two_lines`, `left`,
  `small`, `box`, `fast`, `high78`, `low94`, `small32`,
  `white_no_outline`, `yellow_outline`, `lower`) ; le contrôle `187_control`
  reste à 0 finding. Ces clips n'ont pas de piste audio : Stage 0 les passe
  en `review` sur `audio_codec`, indépendamment de l'OCR.
- Les textes lus aux mêmes instants sont identiques au PoC. `sub_fast`
  contient plusieurs phrases successives : la liste collectée dépend du
  nombre d'échantillons, mais le finding reste stable.
- Temps OCR médian 21,7 s et max 43,5 s par export ; QA complet médian
  35,4 s et max 63,6 s. La cible de 60 s est tenue en médiane et dépassée de
  3,6 s sur le pire export (`300_UJUD - KATIA`, 41,6 s d'OCR).
- 75 tests unitaires `qa` (modèles, parsing noir/gel, specs, segments,
  template, agrégation, écriture atomique, letterbox, décodage YuNet, NMS,
  padding, décodage CTC, composantes, filtres OCR, slugs, scan de lot,
  sélection de l'instant de preuve, empreinte de cache, masque alpha,
  transformations d'overlay, résolution des liens symboliques et agrégation
  des logos).

### Stage 1 logos

- 35 exports, `--no-face --no-evidence --workers 4` : 30 `pass`, 3
  `not_applicable` (sans `.ecproj`) et 2 exports en `review` (270, 4
  findings).
- 386 détections filtrées, 259 masquées par un overlay déclaré (67 %).
- 32 exports évalués : **2 faux positifs connus** (270 « MASUPER »/« LIGUEZ »,
  habillage source non déclaré), soit 6,25 %, sous la cible G3 de 10 %.
  Le logo est présent dès les rushes (`MSL1.mov`), donc il s'agit du branding
  de l'émission et non d'un overlay oublié ; les 4 findings restent des
  candidats `review`, sans suppression automatique. Aucun finding sur 295
  (SDM), 191/211/276/287 (LFAUIT), 223 (turbo), 227 (e=M6), 266 (EQC), 268
  (Lorie), 286 (20H10), 298 (les 100/M6+).
- Synthétique : un logo « CHAIN LOGO » persistant 12/12 produit 1 finding
  `logo_residual` ; le même clip avec un overlay PNG déclaré au même endroit
  est entièrement masqué (12 détections, 0 finding) ; un texte présent sur
  moins de la moitié des échantillons ne produit aucun finding.
- Galerie synthétique (76 clips de 6 s sur 22 fonds réels des clips
  synthétiques, bande haute sans texte) : 60/60 positifs détectés (textes de
  24 à 96 px, 4 styles, 8 positions ; IC 95 % de Wilson 94,0–100 %), 0/16
  faux positifs (8 masqués, 4 transitoires, 4 négatifs), 8/8 masquages
  effectifs. La génération et l'évaluation sont
  `gen_logo_gallery.py` et `eval_logo_gallery.py` dans
  `/media/kidpixel/WORK/qa-poc/scripts/`. Limite : texte `drawtext` net et
  overlay synthétique.
- Galerie d'assets réels (56 clips, 13 PNG alpha × 3 échelles, split
  dev/holdout par asset 7/6) : **34/39 positifs** (87,2 %, IC 95 %
  73,3–94,4 %), **0/17 faux positifs**, 13/13 masqués ; à l'échelle de
  production 1,0 : 11/13, à 0,75 : 12/13, à 0,5 : 11/13 ; dev 19/21,
  holdout 15/18. Échecs : M6+ (0/3), Les 100 à 1,0, Gulli à 0,5.
- Le test 736 (`limit_side_len` du PoC Python) a été essayé sur la galerie
  précédente : 22/26 contre 24/26 à 480, avec 0 faux positif dans les deux
  cas. Les boîtes fusionnent (Les 100 : 216 px de haut > 180 ; Gulli carré ;
  M6+ mal reconnu), donc le 480 natif est conservé ; un test fige
  `1088×608` pour la bande logos.
- Le masque et l'agrégation comptent la containment : une boîte OCR qui
  contient l'overlay est masquée (M6+ : 12/12 au lieu de 1/12) et les
  boîtes imbriquées de même texte sont fusionnées (e=m6 à 0,5 récupéré).
- Le lot 35 exports confirme 30 `pass`, 3 `not_applicable` (179), 2 exports
  `review` (270), 4 findings et 264/386 détections masquées (contre 259
  avant la containment). La galerie texte reste 60/60, 0/16 FP, 8/8 masqués.
- Le rappel de défauts réels reste non mesurable sur les GOOD : les positifs
  doivent être rendus depuis les rushes. 270 est confirmé comme branding
  source intentionnel (split screen).
- Vérificateur DINOv2 (probe entraîné sur les 7 assets dev, évalué sur les 6
  assets holdout) : 736 candidats géométriques, 465 au-dessus du seuil 0,50.
  Galerie 56 clips : **39/39 positifs** en union texte + visuel (IC 95 % de
  Wilson 91,0–100 %), dont **5 sauvetages visuels** (Gulli à 0,5, Les 100 à
  1,0, M6+ aux trois échelles), **0/13 masqués**, **0/4 négatifs**. Dev 21/21,
  holdout 18/18 (IC 82,4–100 %).
- Corpus 32 exports avec projet : **0 nouvel export `pass` signalé** ; les 2
  exports 270 restent `review` (2 et 1 findings visuels, en plus des findings
  texte). Les 3 exports 179 sans projet restent sans contrôle logos. Le cas
  191 « LFAUIT » est toujours entièrement masqué.
- Coût DINOv2 : 1,25–1,31 s pour 12 crops sur un export isolé, jusqu'à 5,9 s
  sous contention à 4 workers ; le contrôle texte reste majoritaire.
- QA complet 298 (OCR + logos + visage) : 32,1 s, dont 17,2 s d'OCR, 7,4 s de
  logos et 14,2 s de visage. DINOv2 ajoute ~1,3 s ; `--no-logo-visual`
  retire ce surcoût.
- 439 tests workspace (407 `#[test]` + 32 `#[tokio::test]`).

#### Validation réelle par ablation (2026-11-02)

Parmi les 15 projets GOOD qui déclarent des calques image, 14 disposent d'un
export principal ; ces 14 projets (16 calques) ont été utilisés. Une copie du
`.ecproj` retire ces calques, puis le même MP4 GOOD est contrôlé avec DINOv2
(actif par défaut) : le logo est réel, mais sa déclaration manque. Le projet
d'origine sert de contrôle négatif. Le 15e projet (`266 Ce tueur...`) n'a
qu'un export `_9x16_V2` de réserve et reste exclu.

| Variante | Projets avec finding | Findings | Texte | DINOv2 | Union |
| --- | ---: | ---: | ---: | ---: | ---: |
| GOOD + projet d'origine | **0/14** | 0 | 0 | 0 | 0 |
| GOOD + overlay non déclaré | **14/14** | 26 | 19 | 7 | **14/14** |

Union 14/14 (IC 95 % de Wilson 78,5–100 %), texte 13/14, DINOv2 6/14,
0/14 faux positif avec le projet d'origine. Le cas 298 « The 100 » est le
sauvetage visuel net : texte 0, DINOv2 **2/2**. Un cas 211 « Citroën 2CV »
a un Stage 0 `fail` (`aucun segment`) sans impact sur les findings logos. Les 16 overlays sont confirmés intentionnels par le client ;
les deux exports 270 (split screen) restent `review` et sont labellisés
`intentional`. Détail, preuves et labels :
`/media/kidpixel/WORK/qa-poc/reports/real-ablation/`.

#### Passage en production (2026-11-02)

Le lot est déclaré assez complet pour la production :

- `auto_approve_eligible` devient **vrai** pour un `pass` complet avec les
  contrôles requis exécutés ; tout `review`, `fail` ou contrôle requis
  `not_applicable` reste faux. Le motif est explicite dans
  `auto_approve_reason`.
- DINOv2 passe en **opt-out** : actif par défaut, désactivable avec
  `--no-logo-visual`. L'ancien `--logo-visual` reste accepté sans effet.
- La décision s'appuie sur l'ablation réelle 14/14 et l'absence de faux
  positif avec le projet d'origine. Les limites acceptées restent les logos
  inconnus, les masques partiels et les erreurs de montage non labellisées.
- `qa.json` passe en schéma **1.2.0** et le cache en version **6** pour
  invalider les rapports qui portaient l'ancien `auto_approve_eligible =
  false`.
- Spot-check release : 300 JOSEPH `pass` + auto vrai, 298 GOOD `pass` +
  auto vrai, 298 ablaté `review` + auto faux, 270 GOAL `review` + auto faux ;
  modèle DINOv2 absent → `not_applicable` + auto faux ; `--no-logo-visual`
  → `pass` + auto vrai sans preuve visuelle.

#### Clustering OCR 1.3.0 (2026-11-07, D-051)

- L'ancienne agrégation calculait une moyenne Y de tous les blocs de la bande
  basse ; un sous-titre concurrent au-dessus du bandeau faisait dépasser
  `MAX_Y_DRIFT = 0.04` et supprimait l'épisode entier. Mesures : dérive
  `block_y` 0,0562–0,0642 sur `40 FOOTBALLEUR`, `54` et `58`.
- Le clustering par boîte sépare le bandeau des sous-titres ; le texte
  normalisé ne sert qu'à la dominance. Un cluster `fixed_overlay` est
  persistant (≥ 60 %) et dominant (≥ 80 %) ; sinon `subtitle_burned_in`.
- `qa.json` passe en schéma **1.3.0** et le cache en version **7**.
- Validation sur les rushes 1920×1080 : `40 ABHARTACH`, `40 FOOTBALLEUR`,
  `54` et `58` produisent chacun **un `fixed_overlay`** (persistance 100 %,
  dominance 96–100 %, score 0,978–0,984). `54` détecte en plus un vrai
  sous-titre temporaire (`subtitle_burned_in`, 3 échantillons, dominance
  basse). `sub_fast` (texte changeant toutes les 3 s) donne
  `subtitle_burned_in` avec dominance 29 % ; `181_sub_center` (texte fixe)
  donne `fixed_overlay`. Aucun `fixed_overlay` sur les textes transitoires.
- La catégorie d'un texte statique est désormais `fixed_overlay`, même s'il
  provient d'un sous-titre synthétique : le critère est la persistance et la
  dominance, pas l'intention éditoriale. Le finding reste non bloquant et
  demande une revue.
- Non-régression OCR sur le corpus GOOD (36 exports hors un exclu, OCR seul,
  4 workers) : **36 `pass`, 0 finding**, aucun `fixed_overlay` ni
  `subtitle_burned_in`. Les quelques textes isolés restent sous le seuil de
  trois échantillons.

### Stage 1 visage

- 35 exports, 1 124 échantillons, 745 avec visage, 25 échantillons avec un
  visage coupé, **0 épisode de 3 échantillons consécutifs**, donc 0 finding.
- **0 faux positif** sur les 35 GOOD ; comparaison PoC : 26 échantillons
  coupés isolés, 0 finding.
- Synthétiques : `left_cut` et `right_cut` détectés (1 finding chacun),
  `center` et `profile_shift` non flagués (0 finding).

### Mode lot

- 35 exports, `--no-ocr --no-face --workers 4` : 140,5 s de mur, soit
  **4,01 s/export** (hash inclus), max 25,6 s par export → cible G1 tenue.
- 5 exports complets : `--workers 1` 156,4 s (31,3 s/export) contre
  `--workers 5` 71,5 s (14,3 s/export), soit **×2,19**. Les latences
  individuelles du résumé sont gonflées par la contention ; c'est le débit
  du lot qui compte.
- Un `.mp4` corrompu produit `status = error` sans interrompre le lot ; le
  CLI sort en code 1 et `summary.json` conserve l'erreur de l'export.

## Limites v1

- Logos : 2 exports en `review` sur 270 (branding source intentionnel,
  split screen) et aucun défaut réel labellisé. Un `pass` complet peut être
  auto-approuvé ; tout finding ou contrôle requis non exécuté impose une
  revue.
- DINOv2 est **actif par défaut** (`--no-logo-visual` pour l'opt-out) et
  entraîné sur des assets PNG collés synthétiquement. L'ablation réelle
  valide 14/14 overlays non déclarés, mais elle ne prouve pas le rappel sur
  un logo inconnu ni sur un masque partiellement décalé. Le probe et le
  modèle ne sont pas réentraînés en production ; un nouveau logo inconnu peut
  passer.
- Le plafond de 220 px du vérificateur est calibré sur Les 100 à 1,0 ; un
  logo plus haut ou plus carré reste hors géométrie.
- Le gain DINOv2 est mesuré sur 13 assets seulement (7 dev / 6 holdout) ;
  les 39 cas partagent 22 fonds et ne sont pas indépendants.
- Le modèle DINOv2 n'est pas versionné (24,4 Mo) ; le probe l'est. Sans les
  deux fichiers, `logo_visual` est `not_applicable` et l'auto-approbation est
  refusée.
- Le masque ne couvre que les PNG déclarés ; un habillage incrusté dans la
  source reste indistinguable d'un logo résiduel sans galerie labellisée.
- Détection OCR axis-aligned, sans classifieur d'orientation 180° : les
  sous-titres tournés ou verticaux ne sont pas couverts.
- Côté court de détection fixé à 480 px : réglé pour les exports 9:16
  1080×1920 du corpus. Un format très différent doit être revalidé.
- Les modèles YuNet et PP-OCRv6 ne sont pas versionnés : ils doivent être
  fournis via `--models`.
- Preuves limitées à une frame par finding ; pas de vignette de contexte ni
  de galerie.
- Cache local par empreinte, sans TTL ni purge automatique ; un rapport
  périmé est simplement recalculé. Pas de serveur.
- Chaque échantillon est extrait par un processus ffmpeg ; les deux contrôles
  Stage 1 tournent en parallèle dans chaque worker. Le cache évite de
  recalculer un export inchangé, mais un premier passage reste complet.
- Un lot ne supprime pas les `qa.json` des exports absents du dossier ; le
  `summary.json` fait foi pour le lot courant.
- Pas de `--docs` exploité : le contrôle A6 se fait par `sdm.png` dans le
  `.ecproj`.

## Prochaines étapes

1. Surveiller les auto-approbations en production et conserver
   `--no-logo-visual` comme soupape ; le probe reste un PoC synthétique.
2. Étendre la validation réelle aux logos inconnus, aux masques partiels et
   aux erreurs de montage effectives ; l'ablation couvre les overlays non
   déclarés, pas ces cas.
3. Réserver le VLM local aux frames ambiguës (phase 4).
4. Figer `qa.json` et l'ajouter au contrat si le serveur l'expose un jour.
5. Faire relire les 12 labels dev pré-remplis avant d'étendre le corpus.
