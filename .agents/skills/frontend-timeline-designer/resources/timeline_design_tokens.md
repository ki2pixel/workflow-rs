# Timeline — design tokens et hooks (Vuexy Dark-first, D-085)

## 1. Variables CSS principales (`variables.css` & `themes.css`)

```css
:root {
  --bg-dark: var(--bs-body-bg, #25293c);
  --bg-card: var(--bs-paper-bg, #2f3349);
  --bg-tertiary: #3a3e57;
  --log-bg: #1b1e2e;

  --text-primary: var(--bs-heading-color, #cfcde4);
  --text-secondary: var(--bs-body-color, #acabc1);
  --text-muted: var(--bs-secondary-color, #76778e);

  --border-color: var(--bs-border-color, #44485e);
  --topbar-height: 74px; /* synchronisé dynamiquement via ResizeObserver */

  --accent-primary: var(--bs-primary, #7367f0);
  --accent-secondary: var(--bs-info, #00bad1);
  --status-running: var(--bs-info, #00bad1);
  --status-success: var(--bs-success, #28c76f);
  --status-error: var(--bs-danger, #ff4c51);
  --status-warning: var(--bs-warning, #ff9f43);
  --status-idle: var(--bs-secondary, #808390);
}
```

## 2. Structure HTML

```html
<section id="workflow-steps" class="workflow-pipeline" role="region" aria-label="Pipeline de traitement">
  <div class="pipeline-timeline" role="list">
    <div class="timeline-axis" aria-hidden="true"></div>
    <div class="timeline-row">
      <div class="timeline-rail-column" aria-hidden="true">
        <div class="timeline-node" data-step="STEP1"></div>
      </div>
      <div class="timeline-cards-column">
        <article class="step timeline-step card"
             id="step-STEP1"
             data-step-key="STEP1"
             data-step-name="..."
             data-status="idle"
             role="listitem"
             tabindex="0">
          ...
        </article>
      </div>
    </div>
  </div>
</section>
```

## 3. Hooks JS

| Hook | Contrat |
| --- | --- |
| `#step-STEPn` | Carte d'étape, ne pas renommer |
| `.timeline-step` | Sélecteur de carte |
| `[data-step-key]` | Clé d'étape |
| `[data-status]` | `idle`, `starting`, `running`, `stopping`, `completed`, `failed`, `stopped`, `cancelled`, `initiated` |
| `.run-button` | Lancement |
| `.cancel-button` | Annulation |
| `.specific-log-button` | Logs spécifiques |
| `.custom-sequence-checkbox` | Sélection de séquence |
| `#state-chip-STEPn` | Badge d'état |
| `#progress-bar-STEPn` | Barre de progression |
| `#progress-text-STEPn` | Texte de progression |
| `#global-progress-bar` | Progression globale |
| `#global-progress-text` | Texte global |
| `#logs-column-global` | Modale de logs Bootstrap 5 (`role="dialog"`, `aria-modal="true"`) |
| `#disk-monitor-bar` | Jauge disque `/api/system_monitor` |
| `#webhook-monitor-widget` | Carte ingestion `/api/csv_monitor_status` |

## 4. Auto-scroll

- `scrollManager.scrollToActiveStep(stepKey)`.
- `calculateOptimalScrollPosition(element)` mesure `#topbar-affix` dynamiquement.
- Ne pas utiliser `scrollIntoView()` brut.
- Respecter `prefers-reduced-motion`.
