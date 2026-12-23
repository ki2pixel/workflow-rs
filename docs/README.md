# Documentation de workflow-rs

| Champ | Valeur |
| --- | --- |
| Type | Index |
| Statut | Actif |
| Date | 2026-12-22 |
| Portée | Navigation, taxonomie et règles de maintenance de `docs/` |
| Voir aussi | `../README.md`, `../AGENTS.md`, `../parity/DRIFT.md`, `../memory-bank/activeContext.md` |

Ce répertoire sépare volontairement deux couches :

1. **Documentation vivante** ([`guide/`](guide/), [`pipeline/`](pipeline/), [`crates/`](crates/), [`architecture/API-HTTP.md`](architecture/API-HTTP.md), [`exploitation/`](exploitation/)) : décrit **comment le pipeline Rust fonctionne aujourd'hui**, sans vocabulaire Python legacy.
2. **Preuves, études et historique** ([`lots/`](lots/), [`decisions/`](decisions/), [`etudes/`](etudes/), [`validation/`](validation/), [`architecture/CONTRAT-ENVIRONNEMENT.md`](architecture/CONTRAT-ENVIRONNEMENT.md)) : conserve les bilans de portage, mesures, audits datés et ADR **sans renommer les chemins existants**.

> **Règle anti-duplication** : les fiches vivantes ne recopient ni les tableaux de parité historiques ni les longues validations de `lots/`. Elles documentent l'état courant, les invariants et la configuration TOML, puis renvoient vers `docs/lots/LOT-*.md`, `parity/DRIFT.md` et `docs/decisions/DECISION-*.md`.

> **Un audit ou une validation est une preuve datée, pas un contrat.** En cas de conflit, le code, `architecture/API-HTTP.md`, `parity/DRIFT.md` et les mesures récentes priment.

> **Attention au sens de `docs/`.** Dans les fiches de pipeline et dans le code, `docs/` sans nom de fichier désigne le dossier d'artefacts d'un projet analysé (`<projet>/docs/`, `<projet>/docs/post/`), pas ce répertoire.

## 1. Taxonomie

| Dossier | Couche | Rôle | Statuts dominants |
| --- | --- | --- | --- |
| [`guide/`](guide/) | Vivante | Démarrage rapide, architecture du workspace, guide dev et référence `workflow-cli`. | Actif, Référence |
| [`pipeline/`](pipeline/) | Vivante | Fiches ordonnées `00` → `10` (STEP1–STEP8, post-STEP8 A1–A7 / bypass, QA read-only). | Actif, Référence |
| [`crates/`](crates/) | Vivante | Cartes techniques par crate Rust et frontend web Vuexy (`assets/web`). | Actif, Référence |
| [`architecture/`](architecture/) | Vivante / Historique | API HTTP Axum actuelle (`API-HTTP.md`), contrat `email_proxy.php` et contrat historique de parité (`CONTRAT-ENVIRONNEMENT.md`). | Référence, Historique |
| [`exploitation/`](exploitation/) | Vivante / Historique | Sécurité, monitoring, tests/parité, rétention, reverse proxy Nginx et archive `SYNC-BACKENDS.md`. | Actif, Prêt, Historique |
| [`lots/`](lots/) | Preuves | Bilans d'implémentation par lot historique : périmètre, parité, performance, limites. | Référence, Preuve, Historique |
| [`decisions/`](decisions/) | Preuves | Décisions d'architecture durables (ADR), une par sujet. | Référence |
| [`etudes/`](etudes/) | Preuves | Études d'opportunité et protocoles de spike, hors production. | Référence, Preuve |
| [`validation/`](validation/) | Preuves | Validations de bout en bout et audits datés. | Preuve |

### Statuts

| Statut | Sens |
| --- | --- |
| `Actif` | Fait foi et est appliqué en production ou dans l'exploitation courante. |
| `Prêt` | Procédure validée, pas encore déployée. |
| `Référence` | Spécification, contrat ou bilan stable, consulté pour comprendre et faire évoluer. |
| `Preuve` | Résultat daté d'une validation, d'un audit ou d'un spike ; non normatif. |
| `Historique` | Conservé pour traçabilité ; ne guide plus les décisions. |

## 2. Par où commencer

| Profil | Ordre de lecture |
| --- | --- |
| Nouveau développeur / reprise | [`guide/demarrage.md`](guide/demarrage.md) → [`guide/architecture.md`](guide/architecture.md) → [`guide/developpement.md`](guide/developpement.md) → [`../memory-bank/activeContext.md`](../memory-bank/activeContext.md). |
| Comprendre ou modifier une étape | [`pipeline/00-vue-ensemble.md`](pipeline/00-vue-ensemble.md) → fiche `pipeline/NN-*.md` → fiche `lots/LOT-*.md` liée → [`../parity/DRIFT.md`](../parity/DRIFT.md). |
| Modifier un crate ou le frontend | Fiche [`crates/`](crates/) correspondante → `cargo doc --workspace --no-deps`. |
| Opérateur / exposition réseau | [`exploitation/MONITORING.md`](exploitation/MONITORING.md) → [`exploitation/SECURITE.md`](exploitation/SECURITE.md) → [`exploitation/SWITCH-PUBLIC.md`](exploitation/SWITCH-PUBLIC.md) → [`exploitation/RETENTION.md`](exploitation/RETENTION.md). |
| Valider un changement | [`exploitation/TESTS-ET-PARITE.md`](exploitation/TESTS-ET-PARITE.md) → [`guide/cli.md`](guide/cli.md). |
| Recherche d'une décision | [`decisions/`](decisions/) → [`../memory-bank/decisionLog.md`](../memory-bank/decisionLog.md) → `parity/DRIFT.md`. |
| Préparation STEP9 | [`etudes/ETUDE-STEP9-AGENTIQUE.md`](etudes/ETUDE-STEP9-AGENTIQUE.md) → [`etudes/SPIKE-STEP9-PROTOCOLE.md`](etudes/SPIKE-STEP9-PROTOCOLE.md) → D-029 dans la memory-bank. |
| Agent IA | `../AGENTS.md` → cet index → `.agents/rules/` → fiche `pipeline/` ou `crates/` concernée. |

## 3. Documentation vivante

### 3.1 Guide (`guide/`)

| Document | Rôle | Statut |
| --- | --- | --- |
| [`guide/demarrage.md`](guide/demarrage.md) | Prérequis, compilation release, secrets `launcher.env`, préflight `switch-rust.sh check` et erreurs courantes. | Actif |
| [`guide/architecture.md`](guide/architecture.md) | Cartographie des 8 crates, isolation `paths.base`, verrou matériel, stockage SQLite et trade-offs. | Référence |
| [`guide/developpement.md`](guide/developpement.md) | Conventions Rust, où placer un changement, boucle `fmt`/`clippy`/`test`, tests isolés et sync doc. | Actif |
| [`guide/cli.md`](guide/cli.md) | Référence des 16 sous-commandes `workflow-cli` et exemples sûrs copiables. | Actif |

### 3.2 Pipeline (`pipeline/`)

| # | Document | Portée | Statut |
| --- | --- | --- | --- |
| 00 | [`pipeline/00-vue-ensemble.md`](pipeline/00-vue-ensemble.md) | Diagramme complet, carte des artefacts, bypass SDM/LPHDF et invariants transverses. | Référence |
| 01 | [`pipeline/01-step1-extraction.md`](pipeline/01-step1-extraction.md) | Extraction sécurisée ZIP/RAR/TAR et normalisation 1920×1080 / 25 fps (D-088). | Actif |
| 02 | [`pipeline/02-step2-scenes.md`](pipeline/02-step2-scenes.md) | TransNetV2 ONNX Runtime CUDA, fenêtres 100/50/25, CSV `\r\n`. | Actif |
| 03 | [`pipeline/03-step3-audio.md`](pipeline/03-step3-audio.md) | YAMNet Split Coral, ECAPA-TDNN ONNX, AHC, progression temps réel et cas sans audio (D-002). | Actif |
| 04 | [`pipeline/04-step4-tracking.md`](pipeline/04-step4-tracking.md) | BlazeFace, FaceMesh, blendshapes One-Euro, EfficientDet, parole (D-004). | Actif |
| 05 | [`pipeline/05-step5-reduction.md`](pipeline/05-step5-reduction.md) | Réduction streaming audio/vidéo, ordre des clés (D-003) et arrondis Python. | Actif |
| 06 | [`pipeline/06-step6-ae.md`](pipeline/06-step6-ae.md) | Index `_ae.json` (`dataByFrame`, `audioByFrame`, recommandations de segments). | Actif |
| 07 | [`pipeline/07-step7-finalisation.md`](pipeline/07-step7-finalisation.md) | Archivage SHA-256, publication `/mnt/cache`, manifeste et bypass direct. | Actif |
| 08 | [`pipeline/08-step8-effectcraft.md`](pipeline/08-step8-effectcraft.md) | Gate scripting `effectcraft-cli` headless, `MS_BATCH_*`, `URIError` (D-081), timeout/annulation. | Actif |
| 09 | [`pipeline/09-post-step8.md`](pipeline/09-post-step8.md) | Synthèse actuelle A1–A7, OCR CUDA (D-087), bypass SDM/LPHDF, lots réutilisés (D-090). | Actif |
| 10 | [`pipeline/10-qa.md`](pipeline/10-qa.md) | Contrôle QA read-only après export (`qa.json` schéma `1.5.0`, cache 12, DINOv2, masque MOV). | Actif |

### 3.3 Composants (`crates/`)

| Document | Périmètre | Statut |
| --- | --- | --- |
| [`crates/workflow-server.md`](crates/workflow-server.md) | Serveur Axum `:5019`, catalogue, état, runner, séquences, ordre de bind (D-089). | Actif |
| [`crates/workflow-ingest.md`](crates/workflow-ingest.md) | Moniteur webhook, URL normalization, `download_history`, anti-SSRF et client `email_proxy`. | Actif |
| [`crates/workflow-tpu.md`](crates/workflow-tpu.md) | FFI dynamique TFLite/Edge TPU, signature `edgetpu-custom-op`, `HardwareLock` et spike. | Actif |
| [`crates/workflow-core-schema.md`](crates/workflow-core-schema.md) | Config TOML stricte, isolation `paths.base`, `write_atomic`, `mission` et arrondis `round.rs`. | Actif |
| [`crates/workflow-bridge.md`](crates/workflow-bridge.md) | Pont After Effects (`cuts` et `analyze_manifest`) ; panneau CEP toujours sur Python (D-022). | Référence |
| [`crates/frontend-web.md`](crates/frontend-web.md) | Tableau de bord Vuexy v10.11.1 (`assets/web`), Minijinja, CSP stricte, D-084/D-085. | Actif |

### 3.4 Architecture et contrat (`architecture/`)

| Document | Rôle | Statut |
| --- | --- | --- |
| [`architecture/API-HTTP.md`](architecture/API-HTTP.md) | Référence exacte des 16 routes Axum (`:5019`), auth `X-Worker-Token`, en-têtes CSP et formes JSON. | Référence |
| [`architecture/CONTRAT-EMAIL-PROXY.md`](architecture/CONTRAT-EMAIL-PROXY.md) | Spécification de l'API webhook `email_proxy.php` : endpoints, schémas JSON (index, détail) et typage des missions A7 (D-064). | Référence |
| [`architecture/CONTRAT-ENVIRONNEMENT.md`](architecture/CONTRAT-ENVIRONNEMENT.md) | Contrat **historique** de parité Python → Rust (Gunicorn `:5003`, routes héritées et notes de portage). | Historique |

### 3.5 Exploitation (`exploitation/`)

| Document | Rôle | Statut |
| --- | --- | --- |
| [`exploitation/SECURITE.md`](exploitation/SECURITE.md) | Consolidation : tokens, `allow_remote`, CSP/XSS, anti-SSRF, sanitisation archives, symlinks et commandes destructives. | Actif |
| [`exploitation/MONITORING.md`](exploitation/MONITORING.md) | Préflight `switch-rust.sh`, endpoints de télémétrie, accès aux logs et diagnostic du verrou matériel. | Actif |
| [`exploitation/TESTS-ET-PARITE.md`](exploitation/TESTS-ET-PARITE.md) | Matrice de tests (unitaires inline, release, shadow, `parity/` gelé), isolation `/tmp` et contrats à préserver. | Actif |
| [`exploitation/DEPENDANCES-NATIVES.md`](exploitation/DEPENDANCES-NATIVES.md) | Manifeste SHA-256 ONNX Runtime/CUDA/cuDNN, vérification `config verify-native`, politique `ort` RC et gouvernance CI/audit. | Actif |
| [`exploitation/RETENTION.md`](exploitation/RETENTION.md) | Politique de rétention des données de travail du runtime Rust ; `/mnt/cache` hors-scope. | Actif |
| [`exploitation/SWITCH-PUBLIC.md`](exploitation/SWITCH-PUBLIC.md) | Exploitation locale Rust et exposition publique par reverse proxy Nginx ; compatible backend unique (D-086). | Prêt |
| [`exploitation/SYNC-BACKENDS.md`](exploitation/SYNC-BACKENDS.md) | Fusion historique de l'historique, de la liste STEP1 et des archives STEP7 avant une bascule Python ↔ Rust ; outil retiré par D-086. | Historique |

## 4. Preuves, décisions et historique

### 4.1 Bilans de lots (`lots/`) — par étape

| Étape | Document | Lot | Statut |
| --- | --- | --- | --- |
| STEP1 (extraction, normalisation 1920×1080 D-088) | [`lots/LOT-6-STEP1.md`](lots/LOT-6-STEP1.md) | Lot 6 | Référence |
| STEP2 | [`lots/LOT-2-STEP2.md`](lots/LOT-2-STEP2.md) | Lot 2 | Référence |
| STEP3 | [`lots/LOT-4-STEP3.md`](lots/LOT-4-STEP3.md) | Lot 4 | Référence |
| STEP4 | [`lots/LOT-3-STEP4.md`](lots/LOT-3-STEP4.md) | Lot 3 | Référence |
| STEP5 | [`lots/LOT-1-STEP5.md`](lots/LOT-1-STEP5.md) | Lot 1 | Référence |
| STEP6 | [`lots/LOT-1-STEP6.md`](lots/LOT-1-STEP6.md) | Lot 1 | Référence |
| STEP7 | [`lots/LOT-1-STEP7.md`](lots/LOT-1-STEP7.md) | Lot 1 | Référence |
| STEP8 | [`lots/LOT-1-STEP8.md`](lots/LOT-1-STEP8.md) | Lot 1 | Référence |
| A5/A6, bypass direct SDM/archive-only, template SDM multi-préfixes (D-061) et par mission (D-080), gate OCR A2 opt-in (D-051/D-055), garde-fous Corpus 4 (D-082/D-083) et optimisation parallèle / OCR CUDA (D-087) | [`lots/LOT-9-POST-STEP8.md`](lots/LOT-9-POST-STEP8.md) | Lot 9 | Référence |
| A1 — veto latéral des sources pillarboxées (D-063) | [`lots/LOT-11-A1-VETO-LATERAL.md`](lots/LOT-11-A1-VETO-LATERAL.md) | Lot 11 | Référence |
| A7 — logos de mission depuis les emails (`email_proxy.php`, D-064) | [`lots/LOT-12-A7-MISSIONS.md`](lots/LOT-12-A7-MISSIONS.md) | Lot 12 | Référence |
| A7 — parseur, alias et `tail_overlay` (D-065) | [`lots/LOT-12.1-PARSEUR-ALIAS-TAIL.md`](lots/LOT-12.1-PARSEUR-ALIAS-TAIL.md) | Lot 12.1 | Référence |
| A7 — banque centrale de repli et provenance (D-066), reprise sur asset local corrompu (D-069) | [`lots/LOT-12.2-BANQUE-CENTRALE.md`](lots/LOT-12.2-BANQUE-CENTRALE.md) | Lot 12.2 | Référence |
| A7 — benchmark stratifié, masque QA MOV et canari (D-067) | [`lots/LOT-12.3-BENCHMARK-QA-MOV.md`](lots/LOT-12.3-BENCHMARK-QA-MOV.md) | Lot 12.3 | Référence |

La numérotation des lots ne suit pas celle des étapes : `LOT-3-STEP4` et `LOT-4-STEP3` sont volontairement dans cet ordre historique.

### 4.2 Bilans de lots (`lots/`) — transverses

| Document | Rôle | Statut |
| --- | --- | --- |
| [`lots/LOT-1-BRIDGE.md`](lots/LOT-1-BRIDGE.md) | Pont After Effects `cuts` et `analyze_manifest` ; disponible, le panneau CEP reste sur Python (D-022). | Référence |
| [`lots/LOT-1-SHADOW.md`](lots/LOT-1-SHADOW.md) | Validation shadow STEP5/STEP6 sur 19 vidéos et 20 projets. | Preuve |
| [`lots/LOT-5-ORCHESTRATOR.md`](lots/LOT-5-ORCHESTRATOR.md) | Serveur axum, contrat de polling, séquence, arrêt et bascule 5003/5004 (historique, D-086). | Référence |
| [`lots/LOT-7-INTEGRATION.md`](lots/LOT-7-INTEGRATION.md) | Séquence réelle STEP2 → STEP8 et rollback contrôlé (historique, D-086). | Référence |
| [`lots/LOT-8-INGESTION.md`](lots/LOT-8-INGESTION.md) | Webhook, normalisation d'URL, historique SQLite, cooldown et téléchargement R2/Dropbox. | Référence |
| [`lots/STEP2-WINDOWS.md`](lots/STEP2-WINDOWS.md) | Protocole de validation STEP2 CUDA sous Windows, différé et non exécuté (D-022). | Historique |
| [`lots/LOT-10-QA.md`](lots/LOT-10-QA.md) | Contrôle QA read-only après export humain : Stage 0, OCR PP-OCRv6, logos avec masque `.ecproj` (PNG et MOV alpha, D-067), vérificateur DINOv2 actif par défaut (opt-out), visage YuNet, sidecar de mission A7 (D-064), `qa.json` séparé et auto-approbation conditionnelle. | Référence |

### 4.3 Décisions (`decisions/`)

| Document | Rôle | Statut |
| --- | --- | --- |
| [`decisions/DECISION-ABANDON-TAURI.md`](decisions/DECISION-ABANDON-TAURI.md) | D-028 : abandon du client desktop Tauri, périmètre retiré et procédure de restauration. | Référence |
| [`decisions/DECISION-A1-DETECTEUR-LETTERBOX.md`](decisions/DECISION-A1-DETECTEUR-LETTERBOX.md) | D-057 : détecteur de letterbox A1 natif opt-in, pas d'intégration VapourSynth. | Référence |
| [`decisions/DECISION-A1-NATIVE-GARDE-D058.md`](decisions/DECISION-A1-NATIVE-GARDE-D058.md) | D-058 : A1 natif gardé (option A), Sobel 20 + barres sombres, opt-in `a1_refine_native`. | Acceptée |
| [`decisions/DECISION-GROUNDING-DINO-A2.md`](decisions/DECISION-GROUNDING-DINO-A2.md) | D-060 : Grounding DINO hors production A2, laboratoire seulement, backend local 480 px, Replicate écarté, ONNX non prêt. | Acceptée |
| [`decisions/DECISION-A2-LOGO-PRIOR.md`](decisions/DECISION-A2-LOGO-PRIOR.md) | D-062 : activation pilote de `a2_logo_prior`, détecteur YOLOX maintenu `false`. | Acceptée |

Toute nouvelle décision durable suit la convention `decisions/DECISION-<SUJET>.md`, avec une entrée datée dans [`../memory-bank/decisionLog.md`](../memory-bank/decisionLog.md). Les décisions D-063 à D-091 sont consignées dans le journal des décisions et dans les fiches `lots/` ou `validation/audits/` correspondantes ; elles n'ont pas d'ADR séparé.

### 4.4 Études (`etudes/`)

| Document | Rôle | Statut |
| --- | --- | --- |
| [`etudes/ETUDE-STEP9-AGENTIQUE.md`](etudes/ETUDE-STEP9-AGENTIQUE.md) | Opportunité et faisabilité du post-STEP8 : recadrage 9:16, nettoyage, habillage, rendu, scénarios déterministe, QA agentique et co-monteur. | Référence |
| [`etudes/SPIKE-STEP9-PROTOCOLE.md`](etudes/SPIKE-STEP9-PROTOCOLE.md) | Protocole de spike isolé, corpus, métriques, critères d'acceptation et d'arrêt. | Preuve |
| [`etudes/ETUDE-LOGOS-BANDEAUX-POST-QA.md`](etudes/ETUDE-LOGOS-BANDEAUX-POST-QA.md) | Benchmark des sept dépôts logos/sous-titres, diagnostic A2/QA sur le corpus Camille et architecture cible du gate OCR (D-051). | Référence |
| [`etudes/ETUDE-CORPUS-GOOD-POST-STEP8.md`](etudes/ETUDE-CORPUS-GOOD-POST-STEP8.md) | Étude comparative A1–A6 sur 75 triplets GOOD : matrices A3, validation export, règles de marge A1, seuil A2 et tri A3. | Référence |
| [`etudes/ETUDE-CORPUS-248-POST-STEP8.md`](etudes/ETUDE-CORPUS-248-POST-STEP8.md) | Audit post-STEP8 sur 248 projets finalisés : précision/rappel A1–A5, 7 faux applies pillarbox, 35 revues A2 avec bandeau, et shadow evaluation des flags `a2_logo_prior`/`a2_logo_detector` (D-062). | Référence |
| [`etudes/ETUDE-CORPUS4-POST-STEP8.md`](etudes/ETUDE-CORPUS4-POST-STEP8.md) | Audit post-STEP8 sur 1 200 projets 2026 ; spécification Rust : [`SPEC-RUST-CORPUS4-POST-STEP8.md`](etudes/SPEC-RUST-CORPUS4-POST-STEP8.md) ; shadow run : [`SHADOW-RUN-CORPUS4.md`](etudes/SHADOW-RUN-CORPUS4.md) ; flags activés en production (D-082, D-083). | Référence |
| [`etudes/ETUDE-VSLETTERBOX-A1.md`](etudes/ETUDE-VSLETTERBOX-A1.md) | Étude d'opportunité du détecteur `vapoursynth-letterbox` pour A1 et spike natif opt-in (D-057). | Référence |
| [`etudes/ETUDE-GROUNDING-DINO-A2.md`](etudes/ETUDE-GROUNDING-DINO-A2.md) | Spike Grounding DINO pour A2 et les logos source (D-060). | Preuve |
| [`etudes/ETUDE-YOLO-ONNX-A2.md`](etudes/ETUDE-YOLO-ONNX-A2.md) | Détecteur local ONNX/YOLOX-Nano en Rust (`ort`), annotation-only (`a2_logo_detector = false`). | Preuve |
| [`etudes/Architecture_QA_Vidéo_Locale.md`](etudes/Architecture_QA_Vidéo_Locale.md) | Note de décision du scénario B : cascade QA locale, `qa.json` séparé et commande `workflow-cli qa run`. | Référence |

Ces documents ne décrivent pas la production courante : la décision D-029 maintient la consolidation déterministe avant tout STEP9 agentique.

### 4.5 Validation et audits (`validation/`)

| Document | Rôle | Statut |
| --- | --- | --- |
| [`validation/VALIDATION-STEP1-8.md`](validation/VALIDATION-STEP1-8.md) | Chaîne complète STEP1 → STEP8 sur `1720 Camille.zip`, isolation et contrôles d'intégrité. | Preuve |
| [`validation/audits/2026-10-24-audit-backend-rust.md`](validation/audits/2026-10-24-audit-backend-rust.md) | Audit backend : architecture, concurrence, sécurité, contrats, constats P0/P1/P2 et remédiation. | Preuve |
| [`validation/audits/2026-11-16-audit-backend-rust.md`](validation/audits/2026-11-16-audit-backend-rust.md) | Audit backend : revue d'architecture, sécurité (SSRF), concurrence (SQLite), durabilité I/O et remédiations P1 (D-070) et P2/P3 (D-071). | Preuve |
| [`validation/audits/2026-11-16-audit-frontend-rust.md`](validation/audits/2026-11-16-audit-frontend-rust.md) | Audit frontend zéro-build ; les douze constats AUD-FE-01 → AUD-FE-12 sont clos (D-074 → D-079). | Preuve |

Les audits futurs suivent la convention `validation/audits/AAAA-MM-JJ-<sujet>.md`.

## 5. Conventions de rédaction

- Les renvois entre documents utilisent des chemins **repo-relatifs** en backticks, par exemple `docs/pipeline/08-step8-effectcraft.md` ou `docs/lots/LOT-1-STEP8.md`.
- Les liens Markdown relatifs sont réservés à cet index, où ils sont relatifs à `docs/`.
- `docs/` sans nom de fichier désigne toujours un dossier d'artefacts de projet, jamais ce répertoire.
- Un nouveau document va dans le dossier de sa catégorie, sans renommer les fichiers existants, et gagne une ligne dans cet index.
- Les documents sont en français ; les commits restent en anglais.

## 6. Correspondance ancien → nouveau

Cette table facilite la transition depuis l'ancienne organisation à plat. Les chemins de la colonne « Avant » ne sont plus valides.

| Avant | Après |
| --- | --- |
| `docs/CONTRAT-ENVIRONNEMENT.md` | [`architecture/CONTRAT-ENVIRONNEMENT.md`](architecture/CONTRAT-ENVIRONNEMENT.md) |
| `docs/DECISION-ABANDON-TAURI.md` | [`decisions/DECISION-ABANDON-TAURI.md`](decisions/DECISION-ABANDON-TAURI.md) |
| `docs/RETENTION.md` | [`exploitation/RETENTION.md`](exploitation/RETENTION.md) |
| `docs/SWITCH-PUBLIC.md` | [`exploitation/SWITCH-PUBLIC.md`](exploitation/SWITCH-PUBLIC.md) |
| `docs/SYNC-BACKENDS.md` | [`exploitation/SYNC-BACKENDS.md`](exploitation/SYNC-BACKENDS.md) |
| `docs/ETUDE-STEP9-AGENTIQUE.md` | [`etudes/ETUDE-STEP9-AGENTIQUE.md`](etudes/ETUDE-STEP9-AGENTIQUE.md) |
| `docs/SPIKE-STEP9-PROTOCOLE.md` | [`etudes/SPIKE-STEP9-PROTOCOLE.md`](etudes/SPIKE-STEP9-PROTOCOLE.md) |
| `docs/LOT-1-BRIDGE.md` | [`lots/LOT-1-BRIDGE.md`](lots/LOT-1-BRIDGE.md) |
| `docs/LOT-1-SHADOW.md` | [`lots/LOT-1-SHADOW.md`](lots/LOT-1-SHADOW.md) |
| `docs/LOT-1-STEP5.md` | [`lots/LOT-1-STEP5.md`](lots/LOT-1-STEP5.md) |
| `docs/LOT-1-STEP6.md` | [`lots/LOT-1-STEP6.md`](lots/LOT-1-STEP6.md) |
| `docs/LOT-1-STEP7.md` | [`lots/LOT-1-STEP7.md`](lots/LOT-1-STEP7.md) |
| `docs/LOT-1-STEP8.md` | [`lots/LOT-1-STEP8.md`](lots/LOT-1-STEP8.md) |
| `docs/LOT-2-STEP2.md` | [`lots/LOT-2-STEP2.md`](lots/LOT-2-STEP2.md) |
| `docs/LOT-3-STEP4.md` | [`lots/LOT-3-STEP4.md`](lots/LOT-3-STEP4.md) |
| `docs/LOT-4-STEP3.md` | [`lots/LOT-4-STEP3.md`](lots/LOT-4-STEP3.md) |
| `docs/LOT-5-ORCHESTRATOR.md` | [`lots/LOT-5-ORCHESTRATOR.md`](lots/LOT-5-ORCHESTRATOR.md) |
| `docs/LOT-6-STEP1.md` | [`lots/LOT-6-STEP1.md`](lots/LOT-6-STEP1.md) |
| `docs/LOT-7-INTEGRATION.md` | [`lots/LOT-7-INTEGRATION.md`](lots/LOT-7-INTEGRATION.md) |
| `docs/LOT-8-INGESTION.md` | [`lots/LOT-8-INGESTION.md`](lots/LOT-8-INGESTION.md) |
| `docs/LOT-9-POST-STEP8.md` | [`lots/LOT-9-POST-STEP8.md`](lots/LOT-9-POST-STEP8.md) |
| `docs/LOT-10-QA.md` | [`lots/LOT-10-QA.md`](lots/LOT-10-QA.md) |
| `docs/STEP2-WINDOWS.md` | [`lots/STEP2-WINDOWS.md`](lots/STEP2-WINDOWS.md) |
| `docs/VALIDATION-STEP1-8.md` | [`validation/VALIDATION-STEP1-8.md`](validation/VALIDATION-STEP1-8.md) |
| `docs/audits/2026-10-24-audit-backend-rust.md` | [`validation/audits/2026-10-24-audit-backend-rust.md`](validation/audits/2026-10-24-audit-backend-rust.md) |
| `docs/audits/2026-11-16-audit-backend-rust.md` | [`validation/audits/2026-11-16-audit-backend-rust.md`](validation/audits/2026-11-16-audit-backend-rust.md) |
| `docs/temp/email_proxy.md` | [`architecture/CONTRAT-EMAIL-PROXY.md`](architecture/CONTRAT-EMAIL-PROXY.md) |
