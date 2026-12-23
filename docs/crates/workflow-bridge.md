# `workflow-bridge` — Pont After Effects

**TL;DR** : `workflow-bridge` est un binaire autonome qui implémente les deux calculs JSON du panneau After Effects (`mode = "cuts"` et `analyze_manifest`) à parité stricte. Il reste prêt à l'emploi mais n'est **pas** branché en production : le panneau CEP continue d'appeler Python (D-022).

## Organisation interne

| Fichier (`crates/workflow-bridge/src/`) | Responsabilité |
| --- | --- |
| `main.rs` | Interface `--manifest_path` / `--output_path`, chargement des entrées, mode `analyze_manifest`, format de sortie direct ou `{"error": ...}` |
| `cuts.rs` | Conversion du CSV de scènes en segments de composition (`mode = "cuts"`), avec le parseur CSV RFC 4180/BOM partagé de `workflow-core` (timecodes quotés à virgule) |

`workflow-bridge` ne dépend d'aucune bibliothèque spécifique à Linux : il ne lie que `workflow-core` et `workflow-schema`.

## Statut réel

- **Parité validée** : identique au pont Python sur les cuts CSV (4 projets), 273 calques `analyze_manifest`, 4 entrées `_ae.json` et les overrides de configuration (`docs/lots/LOT-1-BRIDGE.md`).
- **Hors bascule (D-022)** : la compilation `.exe` Windows et le branchement dans le JSX/CEP After Effects sont abandonnés. La production `workflow-rs` cible Linux et génère ses projets en headless via `effectcraft-cli` (STEP8).

## Construction et invocation

```sh
cargo build --release -p workflow-bridge
./target/release/workflow-bridge \
  --manifest_path /tmp/ms_manifest.json \
  --output_path /tmp/ms_results.json
```

Le préfixe `[PY] Error:` est volontairement conservé sur `stderr` en cas d'erreur d'écriture pour compatibilité avec le parseur du panneau.

## Références

- Bilan de lot et benchmarks (cuts 21×) : `docs/lots/LOT-1-BRIDGE.md`
- Décision Windows/CEP : D-022 (`parity/DRIFT.md`)
