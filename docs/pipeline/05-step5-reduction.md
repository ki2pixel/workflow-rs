# STEP5 — Réduction JSON audio et vidéo

**TL;DR** : STEP5 réduit en streaming le JSON brut de STEP4 en `<stem>_tracking.json` (avec `tracking_analytics` et `temporal_alignment`) et allège `_audio.json` en conservant l'en-tête (`fps`, `total_frames`) avant `frames_analysis` (D-003).

## Le problème adressé

Le JSON brut de STEP4 dépasse souvent plusieurs mégaoctets à cause des `blendshapes` frame par frame. Charger tout en mémoire pour le consommer ensuite dans STEP6 ou After Effects ralentit la chaîne et fait exploser la RAM. STEP5 réduit les deux flux en gardant la parité sémantique à `1e-6` près et des résultats idempotents.

## Rôle et invariants

### Réduction audio (`step5 audio`)

- Conserve uniquement `frame` et `audio_info` dans `frames_analysis`, compte les locuteurs et préserve `speaker_embeddings`.
- Écrit `fps` et `total_frames` **avant** `frames_analysis` (`serde_json` avec `preserve_order`), afin qu'une seconde passe conserve les métadonnées (D-003).
- Sans `--output`, réécrit le fichier d'entrée de façon atomique (comportement de production).

### Réduction vidéo (`step5 video`)

- Lecture streaming des frames STEP4 : sur le chemin rapide typé (`expression_summary = false`), les `blendshapes` et champs inutilisés sont sautés sans allocation. Le chemin rapide conserve les valeurs brutes comme le chemin `Value` (identifiants ou nombres sous forme de chaîne tolérés, `speaking_sources.audio = {}` remet `active_speakers` à `[]`) et ignore les éléments `tracked_objects` non objets.
- Bascule sur le chemin `Value` lorsque `expression_summary = true`.
- Écriture atomique durable : fichier caché unique voisin (`fsutil::create_hidden_temp`), `sync_all`, puis `fsutil::publish` (renommage + synchronisation du parent) ; aucun `.tmp` prévisible.
- Calcule `tracking_analytics` et `temporal_alignment` :
  - `objects_total` compte les identifiants uniques, pas les instances ;
  - `presence_ratio = presence_frames / frames_total` ;
  - `avg_objects_per_frame` divise par `frames_with_objects` ;
  - `temporal_alignment` conserve `video_fps = null` si STEP4 ne fournit pas `fps`.
- Arrondis : utilise obligatoirement `workflow_schema::round::{round2, round4, round_to}` (half-to-even Python).
- Sans `--output`, écrit `<stem>_tracking.json` (ou réécrit en place un fichier déjà nommé `_tracking.json`).

### Mode batch (`step5 project`)

Appelé par `workflow-server` : traite tous les projets de `--work-dir` correspondant à `--keyword` (`steps.filter.keyword`, vide = tous). Le filtre s'applique au nom du dossier projet (`file_name()`), jamais au chemin parent. La ligne `Succès:` n'est émise pour un projet que s'il n'a produit aucun échec ; sinon une ligne `Échec:` est émise.

## Entrées et sorties

| Sens | Chemin | Détails |
| --- | --- | --- |
| Entrée audio | `<stem>_audio.json` | Sortie STEP3 (ou déjà réduit, idempotent) |
| Sortie audio | `<stem>_audio.json` (ou `--output`) | Réécriture atomique |
| Entrée vidéo | `<stem>.json` (ou `_tracking.json`) | Sortie STEP4 brute (ou déjà réduite, idempotent) |
| Sortie vidéo | `<stem>_tracking.json` (ou `--output`) | Enrichi avec `tracking_analytics` et `temporal_alignment` |

## Configuration TOML (`[steps.step5]`)

```toml
[steps.step5]
tracking_analytics = true
expression_summary = false
expression_keys = ["jawOpen"]
```

## Commandes

```sh
# Mode orchestrateur (tous les projets)
./target/release/workflow-cli step5 project --work-dir /tmp/projets --keyword Camille

# Mode unitaire
./target/release/workflow-cli step5 audio --input /tmp/real_244_audio.json --output /tmp/audio.json
./target/release/workflow-cli step5 video --input /tmp/real_244.json --output /tmp/real_244_tracking.json --audio /tmp/audio.json
```

## Références

- Code : `crates/workflow-steps/src/step5/{mod,audio,video,analytics,batch}.rs`
- Arrondis et schémas : `docs/crates/workflow-core-schema.md`
- Bilan de lot, parité et perf (RSS 16 Mio) : `docs/lots/LOT-1-STEP5.md`
- Shadow 57/57 puis 162/162 : `docs/lots/LOT-1-SHADOW.md`
- Quirks : D-003 (`parity/DRIFT.md`)
