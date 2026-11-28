# Frontend web

Interface web de `workflow-rs` basée sur **Vuexy v10.11.1** (Bootstrap 5.3.5, mode sombre par défaut via `data-bs-theme="dark"`) :

- `templates/index_new.html` : gabarit Minijinja principal (layout 2 colonnes `layout-without-menu`, navbar sticky, panneau latéral télémétrie + téléchargements, offcanvas Réglages, modales Bootstrap 5) ;
- `static/vendor/vuexy-core.css` : noyau CSS Vuexy / Bootstrap 5.3.5 (100 % hors-ligne, sans URL externe) ;
- `static/vendor/tabler-subset.css` : sous-ensemble d'icônes Tabler en `mask-image` SVG inline (`data:image/svg+xml`) ;
- `static/vendor/bootstrap.bundle.min.js` : bundle officiel Bootstrap 5.3.5 + Popper (sans `eval`, compatible CSP `'self'`) ;
- `static/css/` : `variables.css`, `themes.css`, `base.css`, `vuexy-workflow.css` ;
- `static/` : modules ES natifs (`AppState`, `DOMBatcher`, `DOMDiff`, `PollingManager`, `uiUpdater`, `popupManager`, etc.) ;
- `sound-design/` : sons du panneau.

`index_new.html` est rendu par Minijinja après remplacement des appels `url_for('static', ...)` et du filtre `tojson` de Flask dans `crates/workflow-server/src/http.rs`.

## Écarts assumés avec le legacy (`D-085`)

- **Refonte visuelle Vuexy (D-085)** : `assets/web` diverge désormais visuellement du frontend Python `/home/kidpixel/workflow_mediapipe` (qui reste intact comme chemin de rollback `:5003`). Les contrats HTTP/JSON, les IDs DOM de suivi (`#step-STEPn`, `#logs-column-global`, etc.) et la CSP stricte sans `eval` ni CDN externe sont préservés.
- **Thème par défaut** : `Vuexy Dark` (`data-bs-theme="dark"`, clé `dark-pro`) par défaut, avec bascule rapide vers `Vuexy Light` (`light-mode`).
- **Télémétrie étendue** : exposition de la jauge Disque et du nom du GPU depuis `/api/system_monitor`, ainsi que du widget `Ingestion Webhook` via `/api/csv_monitor_status`.
- `PollingManager` accepte `pauseWhenHidden` : `systemMonitor`, `localDownloadsStatus` et `csvMonitorStatus` sont suspendus quand `document.hidden` passe à vrai, puis rafraîchis au focus (`D-028`).
- L'auto-ouverture de l'overlay de logs reste désactivée par défaut (`ui.autoOpenLogOverlay = false`).
- Le focus du popup est mémorisé dans `popupManager.js`, hors d'`AppState` (`D-084`). `findStateChanges()` ne parcourt que les objets simples.
