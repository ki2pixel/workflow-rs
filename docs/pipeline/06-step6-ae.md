# STEP6 — Pré-traitement After Effects (`_ae.json`)

**TL;DR** : STEP6 fusionne `<stem>_tracking.json`, `<stem>_audio.json` et `<stem>.csv` en un index par frame (`<stem>_ae.json`) enrichi avec `is_speaking`, `tier` et `segment_recommendations`, écrit de manière atomique et indentée.

## Le problème adressé

Le script JSX / After Effects ne peut pas re-parcourir un tracking massif frame par frame à chaque calcul de segment. `<stem>_ae.json` sert d'index direct par frame (`dataByFrame` et `audioByFrame`) accompagné des recommandations prêtes à consommer.

## Rôle et invariants

- **`dataByFrame`** : index filtré sur `face_landmarker` et `object_detector/person`, enrichi avec `is_speaking` et `tier`. Ne contient que les frames ayant au moins un objet retenu.
- **`maxFrame`** : inclut aussi les frames sans objet retenu (différent de la dernière clé de `dataByFrame`).
- **`audioByFrame` et `audioMaxFrame`** : index frame par frame de l'audio réduit.
- **`segment_recommendations`** : parsing CSV via le helper RFC 4180/BOM partagé (`Frame In` / `Frame Out`, repli timecodes à virgule) et notation des segments (y compris les cas sans candidat, `tier = 0`).
- **Mode batch (`step6 project`)** : le mot-clé filtre le nom du dossier projet (`file_name()`), et `Succès:` n'est émis que si le projet n'a produit aucun échec (`Échec:` sinon). En mode `analyze_manifest`, une erreur de lecture ou un JSON invalide remonte désormais en erreur au lieu d'un index vide silencieux.
- **Champs recopiés sans recalcul** : `total_frames`, `tracking_analytics`, `temporal_alignment`, `expression_summary` et `speaker_embeddings` proviennent directement de STEP5.
- **Écriture atomique** : fichier temporaire voisin + `rename`, JSON indenté, ordre des clés préservé.

## Entrées et sorties

| Sens | Chemin | Détails |
| --- | --- | --- |
| Entrées | `<stem>_tracking.json`, `<stem>_audio.json`, `<stem>.csv` | Produits par STEP5 et STEP2 |
| Sortie | `<stem>_ae.json` | Consommé par le flux AE / STEP8 (`MediaSolution.jsx`) |

## Configuration TOML (`[steps.step6]`)

```toml
[steps.step6]
spread_threshold = 200
enable_confidence_weighting = true
confidence_weight = 0.35
label_high_spread = 12
label_stable = 3
label_fallback_center = 1
```

## Commandes

```sh
# Mode orchestrateur (tous les projets)
./target/release/workflow-cli step6 project --work-dir /tmp/projets --keyword Camille

# Mode unitaire
./target/release/workflow-cli step6 build \
  --tracking /tmp/real_244_tracking.json \
  --audio /tmp/real_244_audio.json \
  --csv /tmp/real_244.csv \
  --output /tmp/real_244_ae.json
```

## Limites connues

- STEP6 charge le tracking et l'audio complets en `Value` avant de sérialiser l'index (RSS mesuré < 44 Mio sur les projets de référence ; pas encore en streaming).
- L'ancien mode `analyze_manifest` destiné au panneau After Effects vit dans `workflow-bridge` (`docs/crates/workflow-bridge.md`), mais le panneau CEP continue d'appeler Python (D-022).

## Références

- Code : `crates/workflow-steps/src/step6.rs`
- Bilan de lot et parité : `docs/lots/LOT-1-STEP6.md`
- Shadow 57/57 puis 162/162 : `docs/lots/LOT-1-SHADOW.md`
