# Frontend web (`assets/web`)

**TL;DR** : L'interface web est un tableau de bord **Vuexy v10.11.1 / Bootstrap 5.3.5** sans étape de build (ES modules natifs, 100 % hors-ligne, CSP stricte), servi et rendu par Minijinja depuis `workflow-server` sur `:5019`. Aucun client desktop natif Tauri n'est maintenu (D-028).

## Architecture

| Chemin (`assets/web/`) | Rôle |
| --- | --- |
| `templates/index_new.html` | Gabarit Minijinja (layout 2 colonnes `layout-without-menu` : timeline + panneau latéral sticky télémétrie/webhook/téléchargements, offcanvas Réglages, modales Bootstrap 5) |
| `static/vendor/vuexy-core.css` | Noyau CSS Vuexy / Bootstrap 5.3.5 hors-ligne (sans CDN externe) |
| `static/vendor/bootstrap.bundle.min.js` | Bootstrap 5.3.5 + Popper sans `eval` (compatible CSP `'self'`) |
| `static/vendor/tabler-subset.css` | Sous-ensemble d'icônes Tabler en `mask-image` SVG inline |
| `static/css/` | `variables.css`, `themes.css`, `base.css`, `vuexy-workflow.css` |
| `static/` | Modules ES : `AppState`, `DOMBatcher`, `DOMDiff`, `PollingManager`, `uiUpdater`, `popupManager`, `apiService`, `themeManager`, `downloadsListManager`, `scrollManager`, `eventHandlers`, `csvWorkflowPrompt`, `main.js`, `utils/logPatterns.js` |
| `sound-design/` | Sons servis sur `/sound-design/*` |

Côté Rust, `crates/workflow-server/src/http.rs` prétraite les expressions héritées Flask (`url_for('static', ...)`, `tojson`) avant le rendu Minijinja, injecte `<meta name="worker-token">` et applique `Cache-Control: no-store` sur `/static/*`.

## Écarts assumés avec l'ancien frontend (D-084, D-085)

- **Refonte visuelle Vuexy (D-085)** : visuel distinct du legacy archivé (D-086), mais contrats HTTP/JSON, IDs DOM (`#step-STEPn`, `#logs-column-global`, etc.) et CSP stricte conservés.
- **Thème par défaut** : `Vuexy Dark` (`data-bs-theme="dark"`, clé `dark-pro`), bascule rapide vers `Vuexy Light` (`light-mode`).
- **Télémétrie enrichie** : jauge Disque, nom GPU (`/api/system_monitor`) et carte `Ingestion Webhook` (`/api/csv_monitor_status`).
- **Suspension hors focus** : `PollingManager` accepte `pauseWhenHidden` pour suspendre `systemMonitor`, `localDownloadsStatus` et `csvMonitorStatus` quand l'onglet est masqué.
- **Overlay de logs (D-084)** : auto-ouverture désactivée par défaut (`ui.autoOpenLogOverlay = false`). Le déclencheur de focus est stocké hors `AppState` dans `popupManager.js`, et `findStateChanges()` ne parcourt que les objets simples afin d'éviter le gel du panneau.

## Règles de maintenance

- Ne jamais introduire de CDN, police distante, `eval`, ni `innerHTML` non échappé (`escapeHtml`).
- Tout appel HTTP (lecture, statut, logs, monitoring ou mutation) passe par `apiService.js`/`utils/workerAuth.js` et envoie `X-Worker-Token` ; la CSP n'autorise ni `'unsafe-inline'` ni style inline.
- Les changements sur l'état de la popup conservent le focus trap et la restauration clavier (`Escape`).
- Toute mise à jour de module ES est servie fraîche grâce à `no-store` côté serveur.

## Références

- Résumé local : `assets/web/README.md`
- Audit frontend clos (AUD-FE-01 → AUD-FE-12) : `docs/validation/audits/2026-11-16-audit-frontend-rust.md`
- Abandon Tauri : `docs/decisions/DECISION-ABANDON-TAURI.md`
- Contrat HTTP consommé : `docs/architecture/API-HTTP.md`
