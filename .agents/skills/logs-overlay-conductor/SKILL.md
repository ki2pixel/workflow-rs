---
name: logs-overlay-conductor
description: Maintenir l'overlay de logs de la copie frontend legacy (focus trap, auto-ouverture, header contextuel).
---

# Logs Overlay Conductor

## Portée

L'overlay de logs vit dans la copie frontend `assets/web` :

- HTML : `assets/web/templates/index_new.html` (`#logs-column-global` `.modal.fade`,
  header, boutons de logs spécifiques).
- CSS : `assets/web/static/vendor/vuexy-core.css`, `assets/web/static/css/vuexy-workflow.css`.
- JS : `uiUpdater.js`, `eventHandlers.js`, `popupManager.js` (Bootstrap 5 `Modal` + repli natif),
  `sequenceManager.js`.
- État : `AppState` (`logPanel`, préférence d'auto-ouverture).

## Principes UX

1. Modale plein écran Bootstrap 5 (`.modal.fade`); `aria-hidden` est togglé par
   `popupManager`, et `#logs-column-global` porte `role="dialog"`,
   `aria-modal="true"` et `aria-labelledby="log-panel-title"` (D-079, D-085),
   comme les modales de séquence.
2. Focus trap complet et restauration du focus à la fermeture.
3. Header contextuel : étape active, statut, timer.
4. Boutons « logs spécifiques » regroupés et accessibles au clavier.
5. Auto-ouverture configurable via `AppState.getAutoOpenLogOverlay()`. La copie
   Rust la désactive par défaut (`ui.autoOpenLogOverlay = false`) ; le toggle
   Settings et la préférence persistée restent effectifs.
6. `prefers-reduced-motion` respecté.
7. Mobile : responsive Bootstrap `.modal-xl` / `max-height: 88vh` (`vuexy-workflow.css`).

## Checklist d'implémentation

- [ ] `#logs-column-global` et `#main-log-output-panel` présents.
- [ ] `aria-hidden` mis à jour par `openPopupUI`/`closePopupUI`.
- [ ] `.specific-log-button` et `data-step` conservés.
- [ ] Focus trap géré par `popupManager`.
- [ ] Fermeture par Échap et bouton `#close-log-panel`.
- [ ] Restauration du focus.
- [ ] Header mis à jour via `AppState`/`uiUpdater`.
- [ ] Auto-ouverture désactivée par défaut, toggle et préférence persistée
      respectés.
- [ ] Styles via variables CSS, pas de couleurs en dur.
- [ ] Test de rendu serveur vert.

## Workflow de modification

1. Effectuer les changements directement dans `assets/web` (l'interface Rust
   Vuexy v10.11.1 diverge visuellement du legacy depuis `D-085`) ; ne jamais
   modifier l'archive legacy `/home/kidpixel/workflow_mediapipe.zip` (D-086).
2. Conserver la référence de focus transitoire hors d'`AppState` (`D-084`) et
   les attributs ARIA de `#logs-column-global` (`D-079`).
3. Relancer `cargo test -p workflow-server --lib`.
4. Vérifier le rendu et la CSP avec une config isolée.

## Diagnostics

| Symptôme | Piste |
| --- | --- |
| Overlay ne s'ouvre pas | `AppState.logPanel.isOpen`, `openLogPanelUI()` |
| Focus bloqué | `popupManager` focus trap, éléments focusables |
| Header vide | `uiUpdater` ne reçoit pas l'étape active |
| Auto-ouverture ignorée | Préférence `AppState` |
| Logs non mis à jour | `fetchAndDisplayLogsForPanel`, polling `apiService` |
| Étapes visibles derrière l'overlay | `workflowWrapper.logs-active`, `hideNonActiveSteps` |
| Mobile cassé | `.logs-content-wrapper` dans `vuexy-workflow.css` |
| Gel pendant polling | Vérifier que `focusedElementBeforePopup` reste hors `AppState` (`D-084`) |

## Règles

- Ne pas ajouter de logique Rust dans l'overlay.
- Ne pas casser les hooks `.specific-log-button`, `data-step`, `aria-*`.
- Ne pas utiliser `innerHTML` sans échappement.
- Ne pas remplacer `PollingManager` par un `setInterval`.
- Ne pas modifier `/home/kidpixel/workflow_mediapipe.zip` ni réintroduire
  `focusedElementBeforePopup` dans `AppState` (`D-084`).

## Références

- `assets/web/README.md`
- `crates/workflow-server/src/http.rs`
- `docs/architecture/CONTRAT-ENVIRONNEMENT.md`
- `.agents/skills/frontend-timeline-designer/SKILL.md`
- `resources/overlay_focus_playbook.md`
