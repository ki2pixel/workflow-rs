/**
 * CSV Workflow Prompt (Vuexy Bootstrap 5 Modal)
 * Prompts users to launch the complete pipeline after a CSV/Dropbox download completes.
 */

import { openPopupUI, closePopupUI } from './popupManager.js';
import { soundEvents } from './soundManager.js';
import { appState } from './state/AppState.js';
import { runStepSequence } from './sequenceManager.js';
import { defaultSequenceableStepsKeys } from './constants.js';
import { showNotification } from './utils.js';
import { DOMUpdateUtils } from './utils/DOMBatcher.js';

let currentCSVPopup = null;
const shownPopups = new Set();
const POPUP_COOLDOWN_MS = 5000;
let lastPopupTime = 0;

function isDropboxUrl(rawUrl) {
    try {
        const u = new URL(String(rawUrl || '').trim());
        const host = (u.hostname || '').toLowerCase();
        return host === 'dropbox.com' || host === 'www.dropbox.com' || host === 'dl.dropboxusercontent.com';
    } catch {
        return false;
    }
}

function isDropboxProxyUrl(rawUrl) {
    try {
        const u = new URL(String(rawUrl || '').trim());
        const host = (u.hostname || '').toLowerCase();
        const path = (u.pathname || '').toLowerCase();
        return (host.includes('workers.dev') || host.includes('worker')) && path.includes('/dropbox/');
    } catch {
        return false;
    }
}

function isDropboxLikeDownload(download) {
    try {
        const isManualOpen = Boolean(download && download.manual_open);
        if (isManualOpen) return false;
        const urlStr = (download && (download.original_url || download.url)) || '';
        const urlType = (download && String(download.url_type || '').toLowerCase()) || '';
        return urlType === 'dropbox' || isDropboxUrl(urlStr) || isDropboxProxyUrl(urlStr);
    } catch {
        return false;
    }
}

export function showCSVWorkflowPrompt(download) {
    if (!isDropboxLikeDownload(download)) {
        return;
    }

    if (shownPopups.has(download.id)) {
        return;
    }

    const now = Date.now();
    if (now - lastPopupTime < POPUP_COOLDOWN_MS) {
        return;
    }

    if (currentCSVPopup) {
        closeCSVWorkflowPrompt();
    }

    shownPopups.add(download.id);
    lastPopupTime = now;

    currentCSVPopup = createPopupOverlay(download);
    const popupRef = currentCSVPopup;
    popupRef.addEventListener('popupClosed', () => {
        if (currentCSVPopup === popupRef) {
            currentCSVPopup = null;
        }
        const ModalClass = globalThis.bootstrap && typeof globalThis.bootstrap.Modal === 'function'
            ? globalThis.bootstrap.Modal
            : null;
        if (ModalClass) {
            ModalClass.getInstance(popupRef)?.dispose();
        }
        if (popupRef.isConnected) {
            popupRef.remove();
        }
    }, { once: true });

    document.body.appendChild(popupRef);
    openPopupUI(popupRef);
    setupPromptEventListeners(download);
    soundEvents.workflowCompletion();
}

function createPopupOverlay(download) {
    const overlay = document.createElement('div');
    overlay.className = 'modal fade popup-overlay csv-workflow-prompt';
    overlay.setAttribute('role', 'dialog');
    overlay.setAttribute('aria-modal', 'true');
    overlay.setAttribute('tabindex', '-1');

    const dialog = document.createElement('div');
    dialog.className = 'modal-dialog modal-dialog-centered modal-lg';

    const popupContent = document.createElement('div');
    popupContent.className = 'modal-content popup-content';

    const header = document.createElement('div');
    header.className = 'modal-header';

    const title = document.createElement('h3');
    title.className = 'modal-title h5 mb-0 popup-title';
    const titleId = `csv-workflow-prompt-title-${Date.now()}`;
    title.id = titleId;
    overlay.setAttribute('aria-labelledby', titleId);

    const isDropbox = isDropboxLikeDownload(download);
    title.textContent = !isDropbox ? 'Nouveau lien disponible' : 'Téléchargement terminé';

    const closeButton = document.createElement('button');
    closeButton.type = 'button';
    closeButton.className = 'btn-close popup-close-button';
    closeButton.setAttribute('aria-label', 'Fermer');
    closeButton.addEventListener('click', () => closeCSVWorkflowPrompt());

    header.appendChild(title);
    header.appendChild(closeButton);

    const contentDiv = document.createElement('div');
    contentDiv.className = 'modal-body';
    contentDiv.innerHTML = createWorkflowPromptContent(download);

    popupContent.appendChild(header);
    popupContent.appendChild(contentDiv);
    dialog.appendChild(popupContent);
    overlay.appendChild(dialog);

    return overlay;
}

function createWorkflowPromptContent(download) {
    const filename = download.filename || 'Fichier téléchargé';
    const downloadTime = DOMUpdateUtils.escapeHtml(download.display_timestamp || 'maintenant');
    const urlStr = (download && (download.original_url || download.url || ''));
    const isFromSmash = (download && (download.url_type === 'fromsmash' || urlStr.toLowerCase().includes('fromsmash.com')));
    const isSwissTransfer = (download && (download.url_type === 'swisstransfer' || urlStr.toLowerCase().includes('swisstransfer.com')));
    const isDropbox = isDropboxLikeDownload(download);
    const isDropboxByTypeOrUrl = (
        (download && String(download.url_type || '').toLowerCase() === 'dropbox')
        || isDropboxUrl(urlStr)
        || isDropboxProxyUrl(urlStr)
    );

    if (!isDropbox) {
        const safeUrl = sanitizeExternalUrl(download.original_url || download.url || '');
        const providerLabel = isFromSmash ? 'FromSmash' : (isSwissTransfer ? 'SwissTransfer' : (isDropboxByTypeOrUrl ? 'Dropbox' : 'Lien Externe'));
        const hiddenId = isFromSmash ? 'csv-fromsmash-hidden-link' : (isSwissTransfer ? 'csv-swisstransfer-hidden-link' : 'csv-external-hidden-link');
        const openBtnId = isFromSmash ? 'csv-open-fromsmash-btn' : (isSwissTransfer ? 'csv-open-swisstransfer-btn' : 'csv-open-external-btn');
        const mainMsg = isFromSmash
            ? 'Un nouveau lien FromSmash est disponible. Ouvrez-le dans un nouvel onglet pour démarrer le téléchargement.'
            : (isSwissTransfer
                ? 'Un nouveau lien SwissTransfer est disponible. Ouvrez-le dans un nouvel onglet pour démarrer le téléchargement.'
                : (isDropboxByTypeOrUrl
                    ? 'Un nouveau lien Dropbox est disponible. Ouvrez-le dans un nouvel onglet pour démarrer le téléchargement.'
                    : 'Un nouveau lien externe est disponible. Cliquez sur « Ouvrir manuellement ».'));
        return `
        <div class="csv-workflow-prompt-content d-flex flex-column gap-4">
            <div class="d-flex align-items-center gap-3 p-3 rounded border bg-body-tertiary">
                <span class="avatar avatar-md"><span class="avatar-initial rounded bg-label-info"><i class="icon-base ti tabler-link icon-20px"></i></span></span>
                <div class="min-w-0 flex-grow-1">
                    <h4 class="h6 mb-1 text-truncate">${DOMUpdateUtils.escapeHtml(filename)}</h4>
                    <small class="text-body-secondary">Reçu à ${downloadTime}</small>
                </div>
            </div>
            <div>
                <p class="mb-2">${mainMsg}</p>
                ${!safeUrl ? '<div class="alert alert-warning mb-0 small">Domaine non autorisé. Ouverture automatique bloquée.</div>' : ''}
            </div>
            <div class="d-flex flex-wrap justify-content-end gap-2">
                <button type="button" id="csv-workflow-dismiss-btn" class="btn btn-label-secondary workflow-dismiss-btn">Plus tard</button>
                <button type="button" id="${openBtnId}" class="btn btn-primary d-inline-flex align-items-center gap-2" ${!safeUrl ? 'disabled' : ''}>
                    <i class="icon-base ti tabler-external-link icon-18px"></i>
                    <span>${isFromSmash || isSwissTransfer || isDropboxByTypeOrUrl ? 'Ouvrir et télécharger' : 'Ouvrir manuellement'}</span>
                </button>
            </div>
            <small class="text-body-secondary">Aucun traitement automatique ne sera lancé pour ce lien (${providerLabel}).</small>
            <a id="${hiddenId}" href="${safeUrl || '#'}" target="_blank" rel="noopener noreferrer" style="display:none;">open</a>
        </div>`;
    }

    return `
        <div class="csv-workflow-prompt-content d-flex flex-column gap-4">
            <div class="d-flex align-items-center gap-3 p-3 rounded border bg-body-tertiary">
                <span class="avatar avatar-md"><span class="avatar-initial rounded bg-label-success"><i class="icon-base ti tabler-download icon-20px"></i></span></span>
                <div class="min-w-0 flex-grow-1">
                    <h4 class="h6 mb-1 text-truncate">${DOMUpdateUtils.escapeHtml(filename)}</h4>
                    <small class="text-body-secondary">Téléchargé à ${downloadTime}</small>
                </div>
            </div>
            <div>
                <p class="mb-3">Votre fichier est prêt. Voulez-vous lancer le workflow complet (étapes 1 à 8) ?</p>
                <div class="p-3 rounded border">
                    <div class="workflow-steps">
                        <span class="badge bg-label-primary">1. Extraction</span>
                        <span class="step-arrow">→</span>
                        <span class="badge bg-label-primary">2. Transitions</span>
                        <span class="step-arrow">→</span>
                        <span class="badge bg-label-primary">3. Audio</span>
                        <span class="step-arrow">→</span>
                        <span class="badge bg-label-primary">4. Tracking</span>
                        <span class="step-arrow">→</span>
                        <span class="badge bg-label-primary">5. JSON</span>
                        <span class="step-arrow">→</span>
                        <span class="badge bg-label-primary">6. Pré-AE</span>
                        <span class="step-arrow">→</span>
                        <span class="badge bg-label-primary">7. Finalisation</span>
                        <span class="step-arrow">→</span>
                        <span class="badge bg-label-primary">8. Media Solution</span>
                    </div>
                </div>
            </div>
            <div class="d-flex flex-wrap justify-content-end gap-2">
                <button type="button" id="csv-workflow-dismiss-btn" class="btn btn-label-secondary workflow-dismiss-btn">Plus tard</button>
                <button type="button" id="csv-workflow-launch-btn" class="btn btn-primary workflow-launch-btn d-inline-flex align-items-center gap-2">
                    <i class="icon-base ti tabler-sparkles icon-18px"></i>
                    <span>Lancer le Workflow Complet</span>
                </button>
            </div>
        </div>`;
}

function closeCSVWorkflowPrompt() {
    if (currentCSVPopup) {
        closePopupUI(currentCSVPopup);
    }
}

function setupPromptEventListeners(download) {
    const urlStr = (download && (download.original_url || download.url || ''));
    const isFromSmash = (download && (download.url_type === 'fromsmash' || urlStr.toLowerCase().includes('fromsmash.com')));
    const isSwissTransfer = (download && (download.url_type === 'swisstransfer' || urlStr.toLowerCase().includes('swisstransfer.com')));
    const isDropbox = isDropboxLikeDownload(download);
    const dismissBtn = document.getElementById('csv-workflow-dismiss-btn');

    if (dismissBtn) {
        dismissBtn.addEventListener('click', () => handleWorkflowDismiss(download));
    }

    if (!isDropbox) {
        const btnId = isFromSmash ? 'csv-open-fromsmash-btn' : (isSwissTransfer ? 'csv-open-swisstransfer-btn' : 'csv-open-external-btn');
        const openBtn = document.getElementById(btnId);
        if (openBtn) {
            openBtn.addEventListener('click', () => openExternalLink(download, { isFromSmash, isSwissTransfer }));
        }
    } else {
        const launchBtn = document.getElementById('csv-workflow-launch-btn');
        if (launchBtn) {
            launchBtn.addEventListener('click', () => handleWorkflowLaunch(download));
        }
    }
}

function openExternalLink(download, { isFromSmash = false, isSwissTransfer = false } = {}) {
    try {
        const rawUrl = (download && (download.original_url || download.url)) || '';
        const safeUrl = sanitizeExternalUrl(rawUrl);
        if (!safeUrl) {
            showNotification('Lien invalide ou domaine non autorisé.', 'error');
            return;
        }

        closeCSVWorkflowPrompt();

        const hiddenId = isFromSmash ? 'csv-fromsmash-hidden-link' : (isSwissTransfer ? 'csv-swisstransfer-hidden-link' : 'csv-external-hidden-link');
        const hiddenA = document.getElementById(hiddenId);
        if (hiddenA && hiddenA.href) {
            hiddenA.click();
        } else {
            globalThis.open(safeUrl, '_blank', 'noopener,noreferrer');
        }

        const provider = isFromSmash ? 'FromSmash' : (isSwissTransfer ? 'SwissTransfer' : 'externe');
        showNotification(`Ouverture du lien ${provider} dans un nouvel onglet...`, 'success');
        soundEvents.workflowStart();
    } catch (e) {
        console.error('[CSV_WORKFLOW_PROMPT] Failed to open external link:', e);
        showNotification("Impossible d'ouvrir le lien.", 'error');
        soundEvents.errorEvent();
    }
}

function sanitizeExternalUrl(url) {
    if (typeof url !== 'string') return null;
    const trimmed = url.trim();
    if (!trimmed) return null;
    try {
        const u = new URL(trimmed);
        if (!['http:', 'https:'].includes(u.protocol)) {
            return null;
        }
        return u.toString();
    } catch {
        return null;
    }
}

async function handleWorkflowLaunch(download) {
    try {
        closeCSVWorkflowPrompt();
        if (appState.getStateProperty('isAnySequenceRunning')) {
            showNotification("Une séquence est déjà en cours. Veuillez attendre qu'elle se termine.", 'warning');
            return;
        }
        soundEvents.workflowStart();
        showNotification(`Lancement du workflow pour "${download.filename}"`, 'success');
        await runStepSequence(defaultSequenceableStepsKeys, "Séquence CSV Auto");
        appState.setState({
            lastCSVAutoLaunch: {
                downloadId: download.id,
                filename: download.filename,
                timestamp: new Date().toISOString(),
                sequenceType: 'CSV Auto'
            }
        }, 'csv_workflow_auto_launched');
    } catch (error) {
        console.error('[CSV_WORKFLOW_PROMPT] Error launching workflow:', error);
        showNotification("Erreur lors du lancement du workflow. Veuillez réessayer.", 'error');
        soundEvents.errorEvent();
    }
}

function handleWorkflowDismiss(download) {
    closeCSVWorkflowPrompt();
    showNotification("Workflow reporté. Vous pouvez le lancer manuellement quand vous le souhaitez.", 'info');
    appState.setState({
        lastCSVPromptDismissal: {
            downloadId: download.id,
            filename: download.filename,
            timestamp: new Date().toISOString()
        }
    }, 'csv_workflow_prompt_dismissed');
}
