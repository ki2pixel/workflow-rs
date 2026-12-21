---
name: frontend-timeline-designer
description: Maintenir le frontend Vuexy de workflow-rs (timeline, AppState, DOMBatcher, Minijinja) et ses écarts documentés (D-085).
---

# Frontend Timeline Designer

## Portée

`assets/web` est l'interface web **Vuexy / Bootstrap 5.3.5** dédiée à `workflow-rs` (D-085 ; le dépôt Python `workflow_mediapipe` est archivé dans `/home/kidpixel/workflow_mediapipe.zip`, D-086) :

- `assets/web/templates/index_new.html` : dashboard 2 colonnes sans sidebar (`layout-without-menu`), timeline, panneau latéral télémétrie/téléchargements, offcanvas Réglages, modales Bootstrap 5 ;
- `assets/web/static/vendor/` : `vuexy-core.css`, `tabler-subset.css`, `bootstrap.bundle.min.js` (v5.3.5 sans `eval`, 100 % hors-ligne/CSP) ;
- `assets/web/static/` : modules ES natifs, CSS (`variables.css`, `themes.css`, `base.css`, `vuexy-workflow.css`), utilitaires ;
- `assets/web/sound-design/` : sons du panneau.

Le serveur Rust ne modifie pas ces fichiers. Il les sert après un prétraitement
Minijinja (`preprocess_template` dans `crates/workflow-server/src/http.rs`) :

- `url_for('static', filename='...')` → `/static/...` ;
- `steps_config.items()` → `steps_config|items` ;
- `csrf_token()` → chaîne vide ;
- `worker_token if worker_token else ''` → `worker_token` ;
- `steps_config | tojson | safe` → `steps_config_json | safe`, sérialisé côté
  Rust.

Le contexte injecte aussi les cartes d'étapes et le jeton worker.

## Principe directeur

**Interface Vuexy propre tout en préservant les contrats.** Depuis la refonte
Vuexy v10.11.1 (`D-085`), `assets/web` diverge visuellement de l'ancien
frontend Python legacy (archivé dans `/home/kidpixel/workflow_mediapipe.zip`,
D-086). Toute évolution UI est effectuée dans `assets/web` et documentée dans
`memory-bank/systemPatterns.md`, sans casser les contrats HTTP/JSON, les IDs
DOM ou la CSP stricte sans `eval`.

Si une adaptation est indispensable (chemin d'API, préférence par défaut,
composant Vuexy), la documenter et la tester côté Rust/navigateur sans
introduire de dépendance npm ni de logique métier dans le frontend.

## Structure clé

| Fichier | Rôle |
| --- | --- |
| `templates/index_new.html` | Timeline, cartes d'étapes, overlay de logs |
| `static/uiUpdater.js` | Mise à jour de l'état et des logs |
| `static/scrollManager.js` | Auto-scroll de la timeline |
| `static/sequenceManager.js` | Séquence personnalisée |
| `static/state/AppState.js` | État immuable |
| `static/utils/DOMBatcher.js` | Mutations DOM batchées |
| `static/utils/DOMDiff.js` | Diff DOM |
| `static/utils/PollingManager.js` | Polling centralisé |
| `static/apiService.js` | Requêtes et jeton worker |
| `static/themeManager.js` | Bascule `data-bs-theme` Vuexy Dark/Light |
| `static/css/variables.css` | Tokens mappés sur `--bs-*` |
| `static/css/themes.css` | Surcharges Dark/Light |
| `static/css/base.css` | Base accessibilité & reduced-motion |
| `static/css/vuexy-workflow.css` | Styles timeline, logs, télémétrie, toasts |

## Patterns à respecter

1. **Structure sémantique** : `.pipeline-timeline[role=list]`,
   `.timeline-step[role=listitem]`, `id="step-{{ step_key }}"`.
2. **AppState immuable** : `AppState.setState()`, abonnements.
3. **DOMBatcher** : toute mutation DOM passe par `scheduleUpdate()`.
4. **Échappement** : `DOMUpdateUtils.escapeHtml()` pour tout contenu dynamique.
5. **DOMDiff** : envelopper les listes dynamiques (`<li>`) dans un conteneur
   (`<ul>`) avant `morph`.
6. **PollingManager** : pas de `setInterval` isolé.
7. **Accessibilité** : `aria-live="polite"`, focus visible,
   `prefers-reduced-motion`.
8. **Auto-scroll** : `scrollToActiveStep()` et
   `calculateOptimalScrollPosition()`, pas de `scrollIntoView()` brut.

## Workflow de modification

1. Effectuer les changements directement dans `assets/web` (thème Vuexy
   v10.11.1 / Bootstrap 5.3.5, `D-085`) et documenter tout écart dans
   `memory-bank/systemPatterns.md` ; l'archive legacy
   `/home/kidpixel/workflow_mediapipe.zip` reste en lecture seule (D-086).
2. Conserver `focusedElementBeforePopup` hors d'`AppState` (`D-084`) et la
   sémantique ARIA de `#logs-column-global` (`D-079`).
3. Relancer les tests de rendu du crate `workflow-server`.
4. Vérifier que `index_new.html` ne contient plus `url_for(` ni `| tojson`.
5. Vérifier que les IDs/classes consommés par le JS n'ont pas changé et que la
   CSP reste stricte (zéro `eval`, zéro CDN).

## Tests

```sh
cargo test -p workflow-server --lib
cargo test -p workflow-server index_renders_without_a_template_engine_specific_filter
cargo test -p workflow-server real_index_template_renders_with_existing_frontend_syntax
```

- Les tests de rendu vérifient le prétraitement Minijinja.
- Il n'y a pas de runner frontend Node dans le dépôt Rust ; ne pas en inventer.
- Pour un test visuel, lancer le serveur sur une config isolée et ouvrir
  `http://127.0.0.1:<port>/`.

## Pièges

| Symptôme | Cause |
| --- | --- |
| Page blanche | Template non prétraité ou erreur Minijinja |
| `url_for` dans le HTML | Remplacement non appliqué |
| `tojson` dans le HTML | Filtre Flask non remplacé |
| Timeline cassée | ID/classe modifié |
| Logs non mis à jour | Polling ou AppState désynchronisé |
| Auto-scroll incorrect | Topbar fixe non prise en compte |
| XSS | `innerHTML` sans échappement |
| Conflit de merge | Fichier modifié directement dans Rust |

## Règles

- Ne pas ajouter de dépendance npm au dépôt Rust.
- Ne pas modifier `assets/web` pour « corriger » un comportement backend.
- Ne pas casser les IDs `#step-STEPn`, `.step`, `.run-button`,
  `.specific-log-button`.
- Ne pas supprimer `data-log-type`, `aria-modal`, `role="dialog"`.
- Documenter toute divergence dans `memory-bank/systemPatterns.md`.

## Références

- `assets/web/README.md`
- `crates/workflow-server/src/http.rs`
- `docs/architecture/CONTRAT-ENVIRONNEMENT.md`
- `.agents/skills/logs-overlay-conductor/SKILL.md`
- `resources/timeline_design_tokens.md`
