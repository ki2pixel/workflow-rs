// downloadsListManager.js
// Dedicated module for managing local downloads list UI (Vuexy list-group)

import * as dom from './domElements.js';
import { domBatcher, DOMUpdateUtils } from './utils/DOMBatcher.js';
import { DOMDiff } from './utils/DOMDiff.js';
import { soundEvents } from './soundManager.js';
import { showNotification } from './utils.js';
import { appState } from './state/AppState.js';

let previousDownloadIds = new Set();

const DOWNLOAD_BADGE_CLASS = {
    pending: 'bg-label-secondary',
    starting: 'bg-label-info',
    downloading: 'bg-label-warning',
    completed: 'bg-label-success',
    failed: 'bg-label-danger'
};

function getIsAnySequenceRunning() {
    return !!appState.getStateProperty('isAnySequenceRunning');
}

function getProcessInfo(stepKey) {
    return appState.getStateProperty(`processInfo.${stepKey}`);
}

export function updateLocalDownloadsListUI(downloadsData) {
    const listEl = dom.getLocalDownloadsList();
    if (!listEl) return;

    const countBadge = document.getElementById('downloads-count-badge');
    const totalCount = Array.isArray(downloadsData) ? downloadsData.length : 0;

    let htmlContent = '';
    if (!downloadsData || downloadsData.length === 0) {
        htmlContent = '<li class="list-group-item downloads-empty text-body-secondary fst-italic text-center px-0">Aucune activité de téléchargement locale récente.</li>';
    } else {
        const currentDownloadIds = new Set();
        downloadsData.forEach(download => {
            if (download.id) {
                currentDownloadIds.add(download.id);
                if (!previousDownloadIds.has(download.id) &&
                    (download.status === 'pending' || download.status === 'downloading')) {
                    soundEvents.csvDownloadInitiation();
                    const filename = download.filename && download.filename !== 'Détermination en cours...'
                        ? download.filename.substring(0, 30) + (download.filename.length > 30 ? '...' : '')
                        : 'nouveau fichier';
                    showNotification(`Mode Auto : Téléchargement démarré — ${filename}`, "info", 5000);
                }
            }
        });

        previousDownloadIds = currentDownloadIds;

        downloadsData.forEach(download => {
            const rawStatus = String(download.status || '').toLowerCase();
            const badgeClass = DOWNLOAD_BADGE_CLASS[rawStatus] || 'bg-label-secondary';
            const escapedOriginalUrl = DOMUpdateUtils.escapeHtml(download.original_url || '');
            const escapedFilename = DOMUpdateUtils.escapeHtml(download.filename || 'Nom inconnu');
            const escapedStatus = DOMUpdateUtils.escapeHtml(download.status || '');
            const escapedDisplayTimestamp = DOMUpdateUtils.escapeHtml(download.display_timestamp || 'N/A');

            const progressHtml = (rawStatus === 'downloading' && typeof download.progress === 'number')
                ? `<span class="badge bg-label-info font-monospace">${download.progress}%</span>`
                : '';

            let messageHtml = '';
            if (download.message) {
                const escapedMessage = DOMUpdateUtils.escapeHtml(download.message);
                const messagePreview = escapedMessage.substring(0, 60) + (escapedMessage.length > 60 ? '...' : '');
                messageHtml = `<small class="message text-body-secondary d-block text-truncate" title="${escapedMessage}">${messagePreview}</small>`;
            }

            const keyAttr = download.id ? ` data-key="${DOMUpdateUtils.escapeHtml(download.id)}"` : '';
            htmlContent += `<li class="list-group-item bg-transparent px-0 py-2 download-status-${DOMUpdateUtils.escapeHtml(rawStatus)}"${keyAttr}>` +
                `<div class="d-flex justify-content-between align-items-start gap-2">` +
                `<div class="min-w-0 flex-grow-1">` +
                `<div class="filename fw-medium text-heading small" title="${escapedOriginalUrl}">${escapedFilename}</div>` +
                `<small class="timestamp text-body-secondary font-monospace">${escapedDisplayTimestamp}</small>` +
                `${messageHtml}` +
                `</div>` +
                `<div class="d-flex flex-column align-items-end gap-1 flex-shrink-0">` +
                `<span class="badge ${badgeClass} status-text text-capitalize">${escapedStatus}</span>` +
                `${progressHtml}` +
                `</div></div></li>`;
        });
    }

    domBatcher.scheduleUpdate('downloads-list-render', () => {
        if (countBadge) {
            countBadge.textContent = String(totalCount);
        }
        const wrapper = listEl.cloneNode(false);
        wrapper.innerHTML = htmlContent;
        DOMDiff.morph(listEl, wrapper);
    });
}

export function updateClearCacheGlobalButtonState(status, message = '') {
    const clearBtn = document.getElementById('clear-disk-cache-global-btn');
    if (!clearBtn) return;

    clearBtn.classList.remove('idle', 'running', 'completed', 'failed');
    const textSpan = clearBtn.querySelector('.button-text');
    const currentStepInfo = getProcessInfo('clear_disk_cache');
    const isOtherSequenceRunning = getIsAnySequenceRunning() && currentStepInfo?.status !== 'running';

    switch (status) {
        case 'idle':
            clearBtn.disabled = isOtherSequenceRunning;
            if (textSpan) textSpan.textContent = "Vider le Cache";
            clearBtn.classList.add('idle');
            break;
        case 'starting':
        case 'initiated':
            clearBtn.disabled = true;
            if (textSpan) textSpan.textContent = "Lancement...";
            clearBtn.classList.add('running');
            break;
        case 'running':
            clearBtn.disabled = true;
            if (textSpan) textSpan.textContent = "Nettoyage...";
            clearBtn.classList.add('running');
            break;
        case 'stopping':
            clearBtn.disabled = true;
            if (textSpan) textSpan.textContent = "Arrêt en cours...";
            clearBtn.classList.add('running');
            break;
        case 'completed':
            clearBtn.disabled = isOtherSequenceRunning;
            if (textSpan) textSpan.textContent = "Cache Vidé";
            clearBtn.classList.add('completed');
            showNotification("Nettoyage du cache disque terminé avec succès.", "success");
            setTimeout(() => updateClearCacheGlobalButtonState('idle'), 5000);
            break;
        case 'failed':
            clearBtn.disabled = isOtherSequenceRunning;
            if (textSpan) textSpan.textContent = "Échec Nettoyage";
            clearBtn.classList.add('failed');
            let notifMessage = "Échec du nettoyage du cache disque.";
            if (message && typeof message === 'string' && message.trim() !== '' && !message.startsWith('<')) {
                notifMessage += ` Détail : ${message.substring(0, 100)}`;
            }
            showNotification(notifMessage, "error");
            setTimeout(() => updateClearCacheGlobalButtonState('idle'), 8000);
            break;
        default:
            clearBtn.disabled = isOtherSequenceRunning;
            if (textSpan) textSpan.textContent = "Vider le Cache";
            clearBtn.classList.add('idle');
    }
}
