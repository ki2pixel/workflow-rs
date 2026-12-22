import * as dom from './domElements.js';
import * as ui from './uiUpdater.js';
import * as api from './apiService.js';
import { initializeEventHandlers } from './eventHandlers.js';
import { POLLING_INTERVAL } from './constants.js';
import { showNotification } from './utils.js';

import { initializeSoundManager } from './soundManager.js';
import { pollingManager } from './utils/PollingManager.js';
import { errorHandler } from './utils/ErrorHandler.js';
import { domBatcher } from './utils/DOMBatcher.js';
import { authenticatedFetch } from './utils/workerAuth.js';

import { appState } from './state/AppState.js';
import { initializeCSVDownloadMonitor } from './csvDownloadMonitor.js';
import { themeManager } from './themeManager.js';

globalThis.addEventListener('unhandledrejection', (event) => {
    console.error('[MAIN] Unhandled promise rejection:', event.reason);
    if (event.reason && event.reason.message &&
        event.reason.message.includes('message channel closed')) {
        event.preventDefault();
    }
});

function setupLocalDownloadsToggle() {
    const section = document.querySelector('.local-downloads-section');
    const btn = document.getElementById('toggle-local-downloads');
    if (!section || !btn) return;

    const visible = !!appState.getStateProperty('ui.localDownloadsVisible');
    section.style.display = visible ? '' : 'none';
    applyLocalDownloadsVisibility(section, btn, visible);

    appState.subscribeToProperty('ui.localDownloadsVisible', (newVal) => {
        applyLocalDownloadsVisibility(section, btn, !!newVal);
    });

    btn.addEventListener('click', () => {
        const current = !!appState.getStateProperty('ui.localDownloadsVisible');
        appState.setState({ ui: { localDownloadsVisible: !current } }, 'downloads_visibility_toggle');
        if (!current) {
            btn.classList.remove('downloads-toggle--alert');
            const currentUI = appState.getStateProperty('ui') || {};
            appState.setState({ ui: { ...currentUI, localDownloadsAlertedOnce: false } }, 'downloads_visibility_reset');
        }
    });

    updateDownloadsToggleAlert(appState.getStateProperty('csvDownloads') || []);
}

function applyLocalDownloadsVisibility(section, btn, visible) {
    domBatcher.scheduleUpdate('downloads-visibility-toggle', () => {
        if (visible) {
            section.style.display = '';
            section.classList.remove('minimized');
            btn.setAttribute('aria-pressed', 'true');
            btn.classList.remove('downloads-toggle--hidden');
            requestAnimationFrame(() => {
                const title = section.querySelector('h2');
                if (title) {
                    safeFocusAndHighlight(title);
                }
            });
        } else {
            btn.setAttribute('aria-pressed', 'false');
            btn.classList.add('downloads-toggle--hidden');
            section.style.display = 'none';
        }
    });
}

function safeFocusAndHighlight(el) {
    if (!el || typeof el !== 'object') return;
    try {
        let removeTabIndex = false;
        if (el !== document.body && el.getAttribute && el.getAttribute('tabindex') === null) {
            el.setAttribute('tabindex', '-1');
            removeTabIndex = true;
        }
        el.focus && el.focus({ preventScroll: true });
        if (el.classList) {
            el.classList.add('section-focus-highlight');
            setTimeout(() => { try { el.classList.remove('section-focus-highlight'); } catch (_) {} }, 450);
        }
        if (removeTabIndex) {
            setTimeout(() => { try { el.removeAttribute('tabindex'); } catch (_) {} }, 500);
        }
    } catch (_) {}
}

function updateDownloadsToggleAlert(downloads) {
    const btn = document.getElementById('toggle-local-downloads');
    const section = document.querySelector('.local-downloads-section');
    if (!btn || !section) return;

    const visible = btn.getAttribute('aria-pressed') === 'true';
    const list = Array.isArray(downloads) ? downloads : [];
    const inProgress = list.some(d => {
        const s = (d && d.status) ? String(d.status).toLowerCase() : '';
        return s === 'downloading' || s === 'starting' || s === 'pending';
    });

    if (!visible && inProgress) {
        btn.classList.add('downloads-toggle--alert');
        try {
            const alerted = !!appState.getStateProperty('ui.localDownloadsAlertedOnce');
            if (!alerted && typeof showNotification === 'function') {
                showNotification('Des téléchargements locaux sont en cours. Cliquez sur Téléchargements pour afficher.', 'info');
                const currentUI = appState.getStateProperty('ui') || {};
                appState.setState({ ui: { ...currentUI, localDownloadsAlertedOnce: true } }, 'downloads_alert_shown');
            }
        } catch (_) {}
    } else {
        btn.classList.remove('downloads-toggle--alert');
        const currentUI = appState.getStateProperty('ui') || {};
        if (currentUI.localDownloadsAlertedOnce) {
            appState.setState({ ui: { ...currentUI, localDownloadsAlertedOnce: false } }, 'downloads_alert_reset');
        }
    }
}

globalThis.addEventListener('error', (event) => {
    console.error('[MAIN] Uncaught error:', event.error);
    errorHandler.handleApiError('uncaught-error', event.error);
});

let stepsConfigData = {};
try {
    stepsConfigData = JSON.parse(document.getElementById('steps-config-data').textContent);
} catch (e) {
    console.error("Could not parse steps_config_data:", e);
}
ui.setStepsConfig(stepsConfigData);

function initializeProcessInfoFromDOM() {
    const initialProcessInfo = {};
    document.querySelectorAll('.step').forEach(s => {
        const stepKey = s && s.dataset ? s.dataset.stepKey : null;
        if (!stepKey) return;
        initialProcessInfo[stepKey] = {
            status: 'idle',
            log: [],
            progress_current: 0,
            progress_total: 0,
            progress_text: '',
            is_any_sequence_running: false
        };
    });
    appState.setState({ processInfo: initialProcessInfo }, 'process_info_init');
}

const LOCAL_DOWNLOAD_POLLING_INTERVAL = POLLING_INTERVAL * 2;
const SYSTEM_MONITOR_POLLING_INTERVAL = 5000;
const WEBHOOK_MONITOR_POLLING_INTERVAL = 15000;

function initializeStateManagement() {
    if (globalThis.location.hostname === 'localhost' || globalThis.location.hostname === '127.0.0.1') {
        appState.subscribe((newState, oldState, source) => {
            console.debug(`[StateManagement] State changed from ${source}:`, {
                changes: findStateChanges(oldState, newState),
                newState: newState
            });
        });
    }

    appState.subscribeToProperty('isAnySequenceRunning', (newValue, oldValue) => {
        if (newValue !== oldValue) {
            ui.updateGlobalUIForSequenceState(newValue);
        }
    });

    appState.subscribeToProperty('activeStepKeyForLogsPanel', (newValue, oldValue) => {
        if (newValue !== oldValue && newValue) {
            domBatcher.scheduleUpdate('logs-panel-update', () => {
                console.debug(`Active step for logs changed to: ${newValue}`);
            });
        }
    });
}

function findStateChanges(oldState, newState) {
    const changes = {};
    const visited = new WeakMap();
    const MAX_DEPTH = 12;

    function isPlainObject(value) {
        if (value === null || typeof value !== 'object') return false;
        const prototype = Object.getPrototypeOf(value);
        return prototype === Object.prototype || prototype === null;
    }

    function compareObjects(oldObj, currentObj, path = '', depth = 0) {
        if (depth > MAX_DEPTH) return;
        if (!isPlainObject(oldObj) || !isPlainObject(currentObj)) return;

        if (visited.has(currentObj) && visited.get(currentObj) === oldObj) return;
        visited.set(currentObj, oldObj);

        for (const key of Object.keys(currentObj)) {
            const currentPath = path ? `${path}.${key}` : key;
            const oldValue = Object.hasOwn(oldObj, key) ? oldObj[key] : undefined;
            const currentValue = currentObj[key];

            if (oldValue instanceof Date && currentValue instanceof Date) {
                if (oldValue.getTime() !== currentValue.getTime()) {
                    changes[currentPath] = { from: oldValue, to: currentValue };
                }
            } else if (isPlainObject(oldValue) && isPlainObject(currentValue)) {
                compareObjects(oldValue, currentValue, currentPath, depth + 1);
            } else if (!Object.is(oldValue, currentValue)) {
                changes[currentPath] = { from: oldValue, to: currentValue };
            }
        }
    }

    compareObjects(oldState, newState);
    return changes;
}

async function pollLocalDownloadsStatus() {
    if (!dom.getLocalDownloadsList()) return;

    try {
        const downloads = await api.fetchLocalDownloadsStatusAPI();
        ui.updateLocalDownloadsListUI(downloads);
        appState.setState({ csvDownloads: downloads }, 'downloads_polled');
        updateDownloadsToggleAlert(downloads);
        errorHandler.clearErrors('localDownloadsStatus', { elementId: 'local-downloads-list' });
    } catch (error) {
        await errorHandler.handlePollingError('localDownloadsStatus', error, {
            elementId: 'local-downloads-list'
        });
    }
}

function setMetricBar(barEl, valueEl, percent, highThreshold = 85, medThreshold = 65) {
    if (!barEl || !valueEl) return;
    const clamped = Math.max(0, Math.min(100, Number(percent) || 0));
    barEl.style.width = `${clamped}%`;
    barEl.setAttribute('aria-valuenow', String(Math.round(clamped)));
    valueEl.textContent = `${clamped.toFixed(1)} %`;
    barEl.dataset.usageLevel = clamped > highThreshold ? 'high' : clamped > medThreshold ? 'medium' : 'low';
}

async function pollSystemMonitor() {
    const monitorWidget = document.getElementById('system-monitor-widget');
    if (!monitorWidget) return;

    try {
        const response = await authenticatedFetch('/api/system_monitor');
        if (!response.ok) {
            monitorWidget.style.opacity = '0.55';
            return;
        }
        const data = await response.json();

        domBatcher.scheduleUpdate('system-monitor-update', () => {
            const cpuPercent = data.cpu_percent || 0;
            setMetricBar(
                document.getElementById('cpu-monitor-bar'),
                document.getElementById('cpu-monitor-value'),
                cpuPercent,
                85,
                60
            );

            const ramDetails = document.getElementById('ram-monitor-details');
            if (data.memory) {
                const memPercent = data.memory.percent || 0;
                setMetricBar(
                    document.getElementById('ram-monitor-bar'),
                    document.getElementById('ram-monitor-value'),
                    memPercent,
                    85,
                    70
                );
                if (ramDetails) {
                    ramDetails.textContent = `${data.memory.used_gb.toFixed(2)} / ${data.memory.total_gb.toFixed(2)} GB`;
                }
            }

            const gpuSection = document.getElementById('gpu-monitor-section');
            const gpuError = document.getElementById('gpu-monitor-error');
            const gpuModelName = document.getElementById('gpu-model-name');
            if (gpuSection && gpuError) {
                if (data.gpu && !data.gpu.error) {
                    gpuSection.style.display = 'block';
                    gpuError.style.display = 'none';
                    if (gpuModelName && data.gpu.name) {
                        gpuModelName.textContent = data.gpu.name;
                    }
                    setMetricBar(
                        document.getElementById('gpu-monitor-bar'),
                        document.getElementById('gpu-monitor-value'),
                        data.gpu.utilization_percent || 0,
                        85,
                        60
                    );
                    const gpuDetails = document.getElementById('gpu-monitor-details');
                    if (gpuDetails) {
                        const temp = data.gpu.temperature_c ?? 'N/A';
                        const memUsed = data.gpu.memory ? data.gpu.memory.used_gb.toFixed(2) : 'N/A';
                        const memTotal = data.gpu.memory ? data.gpu.memory.total_gb.toFixed(2) : 'N/A';
                        gpuDetails.textContent = `${temp}°C | ${memUsed} / ${memTotal} GB`;
                    }
                } else {
                    gpuSection.style.display = 'none';
                    if (gpuModelName) {
                        gpuModelName.textContent = 'Charge & ressources hôte';
                    }
                    if (data.gpu && data.gpu.error) {
                        gpuError.textContent = data.gpu.error;
                        gpuError.style.display = 'block';
                    } else {
                        gpuError.style.display = 'none';
                    }
                }
            }

            const diskSection = document.getElementById('disk-monitor-section');
            const diskDetails = document.getElementById('disk-monitor-details');
            if (diskSection && data.disk) {
                const diskPercent = data.disk.percent || 0;
                setMetricBar(
                    document.getElementById('disk-monitor-bar'),
                    document.getElementById('disk-monitor-value'),
                    diskPercent,
                    90,
                    75
                );
                if (diskDetails) {
                    diskDetails.textContent = `${data.disk.used_gb.toFixed(1)} / ${data.disk.total_gb.toFixed(1)} GB (${data.disk.free_gb.toFixed(1)} GB libres)`;
                }
            }

            const compactLine = document.getElementById('monitor-compact-line');
            if (compactLine) {
                const compactCpu = document.getElementById('compact-cpu');
                const compactRam = document.getElementById('compact-ram');
                const compactGpu = document.getElementById('compact-gpu');
                const compactDisk = document.getElementById('compact-disk');

                if (compactCpu) compactCpu.textContent = `${cpuPercent.toFixed(1)}%`;
                if (compactRam && data.memory) {
                    compactRam.textContent = `${(data.memory.percent || 0).toFixed(0)}%`;
                }
                if (compactGpu) {
                    if (data.gpu && !data.gpu.error && typeof data.gpu.utilization_percent === 'number') {
                        const temp = typeof data.gpu.temperature_c === 'number' ? data.gpu.temperature_c : 'N/A';
                        compactGpu.textContent = `${data.gpu.utilization_percent.toFixed(0)}% (${temp}°C)`;
                    } else {
                        compactGpu.textContent = data.gpu?.error ? 'err' : 'N/A';
                    }
                }
                if (compactDisk && data.disk) {
                    compactDisk.textContent = `${(data.disk.percent || 0).toFixed(0)}%`;
                }
            }

            monitorWidget.style.opacity = '1';
        });

        errorHandler.clearErrors('systemMonitor', { elementId: 'system-monitor-widget' });
    } catch (error) {
        await errorHandler.handlePollingError('systemMonitor', error, {
            elementId: 'system-monitor-widget'
        });
        domBatcher.scheduleUpdate('system-monitor-error', () => {
            monitorWidget.style.opacity = '0.55';
        });
    }
}

async function pollWebhookMonitor() {
    const widget = document.getElementById('webhook-monitor-widget');
    if (!widget) return;

    try {
        const data = await api.fetchCSVMonitorStatusAPI();
        domBatcher.scheduleUpdate('webhook-monitor-update', () => {
            const statusBadge = document.getElementById('webhook-status-badge');
            const endpointBadge = document.getElementById('webhook-endpoint-badge');
            const lastCheckEl = document.getElementById('webhook-last-check');
            const intervalEl = document.getElementById('webhook-interval');
            const failuresEl = document.getElementById('webhook-failures-count');
            const errorBox = document.getElementById('webhook-error-box');

            const monitorStatus = String(data?.csv_monitor?.status || 'stopped').toLowerCase();
            if (statusBadge) {
                const isRunning = monitorStatus === 'running';
                const isError = monitorStatus === 'error';
                statusBadge.className = isRunning
                    ? 'badge rounded-pill bg-label-success'
                    : isError
                        ? 'badge rounded-pill bg-label-danger'
                        : 'badge rounded-pill bg-label-secondary';
                statusBadge.textContent = isRunning ? 'Actif' : isError ? 'Erreur' : 'Arrêté';
            }

            if (endpointBadge) {
                const available = Boolean(data?.webhook?.available);
                endpointBadge.className = available ? 'badge bg-label-success' : 'badge bg-label-secondary';
                endpointBadge.textContent = available ? 'Disponible' : 'Hors ligne / Inactif';
            }

            if (lastCheckEl) {
                const rawCheck = data?.csv_monitor?.last_check;
                if (rawCheck) {
                    const parsed = new Date(rawCheck);
                    lastCheckEl.textContent = Number.isNaN(parsed.getTime()) ? String(rawCheck) : parsed.toLocaleTimeString('fr-FR');
                } else {
                    lastCheckEl.textContent = 'Aucun';
                }
            }

            if (intervalEl) {
                intervalEl.textContent = String(data?.monitor_interval ?? data?.check_interval ?? '--');
            }

            if (failuresEl) {
                failuresEl.textContent = String(data?.failed_urls_count ?? 0);
            }

            if (errorBox) {
                const errMsg = data?.csv_monitor?.error || data?.webhook?.error;
                if (errMsg) {
                    errorBox.textContent = String(errMsg);
                    errorBox.style.display = 'block';
                } else {
                    errorBox.textContent = '';
                    errorBox.style.display = 'none';
                }
            }
        });
    } catch (error) {
        console.debug('[MAIN] Webhook monitor poll failed:', error);
    }
}

function initBootstrapTooltips() {
    const TooltipClass = globalThis.bootstrap && typeof globalThis.bootstrap.Tooltip === 'function'
        ? globalThis.bootstrap.Tooltip
        : null;
    if (!TooltipClass) return;

    document.querySelectorAll('[data-bs-toggle="tooltip"]').forEach(el => {
        TooltipClass.getOrCreateInstance(el, { trigger: 'hover' });
    });
}

function setupTopbarHeightObserver() {
    const topbar = dom.getTopbarAffix();
    if (!topbar) return;

    const syncHeight = () => {
        const h = Math.round(topbar.getBoundingClientRect().height);
        if (h > 0) {
            document.documentElement.style.setProperty('--topbar-height', `${h}px`);
        }
    };

    syncHeight();
    if (typeof ResizeObserver === 'function') {
        const observer = new ResizeObserver(syncHeight);
        observer.observe(topbar);
    } else {
        globalThis.addEventListener('resize', syncHeight);
    }
}

document.addEventListener('DOMContentLoaded', async () => {
    ui.closeLogPanelUI();

    themeManager.init();
    setupTopbarHeightObserver();
    initBootstrapTooltips();

    const initialStatusPromises = [];
    const allStepKeysForInitialStatus = Object.keys(stepsConfigData);

    initializeProcessInfoFromDOM();

    allStepKeysForInitialStatus.forEach(stepKey => {
        initialStatusPromises.push(api.fetchInitialStatusAPI(stepKey));
    });

    try {
        await Promise.all(initialStatusPromises);
    } catch (error) {
        console.warn("[Main.js DOMContentLoaded] Error fetching some initial statuses:", error);
    } finally {
        ui.updateGlobalUIForSequenceState(appState.getStateProperty('isAnySequenceRunning'));
        ui.updateCustomSequenceButtonsUI();
    }

    initializeEventHandlers();
    initializeSoundManager();
    initializeCSVDownloadMonitor();
    initializeStateManagement();

    if (dom.getLocalDownloadsList()) {
        pollingManager.startPolling(
            'localDownloadsStatus',
            pollLocalDownloadsStatus,
            LOCAL_DOWNLOAD_POLLING_INTERVAL,
            { immediate: true, pauseWhenHidden: true }
        );
    }

    setupLocalDownloadsToggle();

    const startSystemMonitorPolling = () => {
        const widget = document.getElementById('system-monitor-widget');
        if (widget) {
            pollingManager.startPolling(
                'systemMonitor',
                pollSystemMonitor,
                SYSTEM_MONITOR_POLLING_INTERVAL,
                { immediate: true, pauseWhenHidden: true }
            );
            return true;
        }
        return false;
    };

    if (!startSystemMonitorPolling()) {
        setTimeout(() => { startSystemMonitorPolling(); }, 1000);
    }

    if (document.getElementById('webhook-monitor-widget')) {
        pollingManager.startPolling(
            'csvMonitorStatus',
            pollWebhookMonitor,
            WEBHOOK_MONITOR_POLLING_INTERVAL,
            { immediate: true, pauseWhenHidden: true }
        );
    }

    setupCompactMode();
    setupSettingsPanel();
    setupSystemMonitorMinimize();
    setupKeyboardShortcuts();
});

function setupCompactMode() {
    const wrapper = typeof dom.getWorkflowWrapper === 'function' ? dom.getWorkflowWrapper() : dom.workflowWrapper;
    if (!wrapper) return;

    appState.setState({ ui: { compactMode: true } }, 'compact_forced_default');
    applyCompactClass(wrapper, true);
    appState.subscribeToProperty('ui.compactMode', (newVal) => {
        applyCompactClass(wrapper, !!newVal);
    });
}

function applyCompactClass(wrapper, enabled) {
    domBatcher.scheduleUpdate('compact-mode-toggle', () => {
        wrapper.classList.toggle('compact-mode', !!enabled);
    });
}

function setupSystemMonitorMinimize() {
    const widget = document.getElementById('system-monitor-widget');
    const btn = document.getElementById('system-monitor-minimize');
    const compactLine = document.getElementById('monitor-compact-line');
    if (!widget || !btn) return;

    const minimized = !!appState.getStateProperty('ui.systemMonitorMinimized');
    applySystemMonitorMinimized(widget, btn, compactLine, minimized);

    appState.subscribeToProperty('ui.systemMonitorMinimized', (newVal) => {
        applySystemMonitorMinimized(widget, btn, compactLine, !!newVal);
    });

    btn.addEventListener('click', (e) => {
        e.stopPropagation();
        const current = !!appState.getStateProperty('ui.systemMonitorMinimized');
        appState.setState({ ui: { systemMonitorMinimized: !current } }, 'system_monitor_toggle');
    });

    widget.addEventListener('click', () => {
        if (widget.classList.contains('minimized')) {
            appState.setState({ ui: { systemMonitorMinimized: false } }, 'system_monitor_restore_click');
        }
    });
}

function applySystemMonitorMinimized(widget, btn, compactLine, minimized) {
    domBatcher.scheduleUpdate('system-monitor-minimized-toggle', () => {
        widget.classList.toggle('minimized', minimized);
        if (compactLine) {
            compactLine.style.display = minimized ? 'flex' : 'none';
            compactLine.setAttribute('aria-hidden', minimized ? 'false' : 'true');
        }
        const icon = btn.querySelector('i');
        if (icon) {
            icon.className = minimized
                ? 'icon-base ti tabler-arrows-maximize icon-18px'
                : 'icon-base ti tabler-arrows-minimize icon-18px';
        }
        btn.setAttribute('aria-label', minimized ? 'Agrandir le moniteur' : 'Réduire le moniteur');
    });
}

function setupSettingsPanel() {
    const toggle = dom.getSettingsToggle();
    const panel = dom.getSettingsPanel();
    if (!toggle || !panel) return;

    const OffcanvasClass = globalThis.bootstrap && typeof globalThis.bootstrap.Offcanvas === 'function'
        ? globalThis.bootstrap.Offcanvas
        : null;

    if (OffcanvasClass && panel.classList.contains('offcanvas')) {
        panel.removeAttribute('hidden');
        const offcanvas = OffcanvasClass.getOrCreateInstance(panel);

        panel.addEventListener('shown.bs.offcanvas', () => {
            toggle.setAttribute('aria-expanded', 'true');
            toggle.setAttribute('aria-label', 'Refermer les réglages');
            if (!appState.getStateProperty('ui.settingsOpen')) {
                appState.setState({ ui: { settingsOpen: true } }, 'settings_offcanvas_shown');
            }
        });

        panel.addEventListener('hidden.bs.offcanvas', () => {
            toggle.setAttribute('aria-expanded', 'false');
            toggle.setAttribute('aria-label', 'Ouvrir les réglages');
            if (appState.getStateProperty('ui.settingsOpen')) {
                appState.setState({ ui: { settingsOpen: false } }, 'settings_offcanvas_hidden');
            }
        });

        const initialOpen = !!appState.getStateProperty('ui.settingsOpen');
        if (initialOpen) {
            offcanvas.show();
        }

        appState.subscribeToProperty('ui.settingsOpen', (open) => {
            if (open) {
                offcanvas.show();
            } else {
                offcanvas.hide();
            }
        });

        toggle.addEventListener('click', () => {
            const next = !appState.getStateProperty('ui.settingsOpen');
            appState.setState({ ui: { settingsOpen: next } }, 'settings_toggle');
        });
        return;
    }

    const initialOpen = !!appState.getStateProperty('ui.settingsOpen');
    applySettingsPanelFallback(panel, toggle, initialOpen);

    appState.subscribeToProperty('ui.settingsOpen', (open) => {
        applySettingsPanelFallback(panel, toggle, !!open);
    });

    toggle.addEventListener('click', () => {
        const next = !appState.getStateProperty('ui.settingsOpen');
        appState.setState({ ui: { settingsOpen: next } }, 'settings_toggle');
    });
}

function applySettingsPanelFallback(panel, toggle, open) {
    domBatcher.scheduleUpdate('settings-panel-update', () => {
        if (!panel || !toggle) return;
        panel.classList.toggle('open', open);
        panel.hidden = !open;
        toggle.setAttribute('aria-expanded', open ? 'true' : 'false');
        toggle.setAttribute('aria-label', open ? 'Refermer les réglages' : 'Ouvrir les réglages');
    });
}

function setupKeyboardShortcuts() {
    document.addEventListener('keydown', (e) => {
        if (e.target && (e.target.tagName === 'INPUT' || e.target.tagName === 'TEXTAREA' || e.target.tagName === 'SELECT' || e.target.isContentEditable)) {
            return;
        }
        if (e.key === 's' || e.key === 'S') {
            e.preventDefault();
            const toggle = dom.getSettingsToggle();
            if (toggle) toggle.click();
        }
    });
}
