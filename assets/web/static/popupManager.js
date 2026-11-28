import * as dom from './domElements.js';
import { appState } from './state/AppState.js';
import { DOMUpdateUtils } from './utils/DOMBatcher.js';

// Référence de focus transitoire : un nœud DOM vivant ne doit jamais entrer
// dans AppState, qui le clonerait ou le parcourrait à chaque mise à jour.
let focusedElementBeforePopup = null;
const boundModalOverlays = new WeakSet();

function getBootstrapModalClass() {
    return globalThis.bootstrap && typeof globalThis.bootstrap.Modal === 'function'
        ? globalThis.bootstrap.Modal
        : null;
}

function captureFocusedTrigger() {
    const currentFocused = document.activeElement;
    if (
        currentFocused &&
        currentFocused !== document.body &&
        currentFocused !== document.documentElement &&
        typeof currentFocused.focus === 'function' &&
        currentFocused.nodeType === Node.ELEMENT_NODE
    ) {
        focusedElementBeforePopup = currentFocused;
    } else {
        focusedElementBeforePopup = null;
    }
}

function restoreFocusedTrigger() {
    const prevFocused = focusedElementBeforePopup;
    focusedElementBeforePopup = null;

    if (prevFocused && typeof prevFocused.focus === 'function') {
        try {
            if (prevFocused.isConnected && document.hasFocus()) {
                if (document.contains(prevFocused) && prevFocused.offsetParent !== null) {
                    prevFocused.focus();
                }
            }
        } catch (error) {
            console.warn('[POPUP] Failed to restore focus to previous element:', error);
        }
    }
}

function ensureBootstrapModalLifecycle(popupOverlay, ModalClass) {
    if (boundModalOverlays.has(popupOverlay)) return;
    boundModalOverlays.add(popupOverlay);

    popupOverlay.addEventListener('shown.bs.modal', () => {
        if (!popupOverlay.hasAttribute('data-visible')) {
            ModalClass.getOrCreateInstance(popupOverlay).hide();
        }
    });

    popupOverlay.addEventListener('hidden.bs.modal', () => {
        popupOverlay.removeAttribute('data-visible');
        popupOverlay.setAttribute('aria-hidden', 'true');
        restoreFocusedTrigger();
        popupOverlay.dispatchEvent(new CustomEvent('popupClosed'));
    });
}

function handlePopupKeydown(event) {
    const popupOverlay = event.currentTarget;
    if (event.key === 'Escape') {
        closePopupUI(popupOverlay);
    }
    if (event.key === 'Tab') {
        const focusableElements = Array.from(
            popupOverlay.querySelectorAll('button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])')
        ).filter(el => el.offsetParent !== null);
        if (focusableElements.length === 0) return;

        const firstElement = focusableElements[0];
        const lastElement = focusableElements[focusableElements.length - 1];

        if (event.shiftKey) {
            if (document.activeElement === firstElement) {
                lastElement.focus();
                event.preventDefault();
            }
        } else if (document.activeElement === lastElement) {
            firstElement.focus();
            event.preventDefault();
        }
    }
}

export function openPopupUI(popupOverlay) {
    if (!popupOverlay) return;

    captureFocusedTrigger();
    popupOverlay.setAttribute('data-visible', 'true');
    popupOverlay.setAttribute('aria-hidden', 'false');

    const ModalClass = getBootstrapModalClass();
    if (ModalClass && popupOverlay.classList.contains('modal')) {
        ensureBootstrapModalLifecycle(popupOverlay, ModalClass);
        const modalInstance = ModalClass.getOrCreateInstance(popupOverlay, {
            backdrop: true,
            keyboard: true,
            focus: true
        });
        modalInstance.show();
        return;
    }

    popupOverlay.style.display = 'flex';
    const focusableElements = popupOverlay.querySelectorAll(
        'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])'
    );

    for (let i = 0; i < focusableElements.length; i++) {
        const element = focusableElements[i];
        if (element.offsetParent !== null && typeof element.focus === 'function') {
            try {
                element.focus();
            } catch (error) {
                console.warn('[POPUP] Failed to focus element in popup:', error);
            }
            break;
        }
    }

    popupOverlay.addEventListener('keydown', handlePopupKeydown);
}

export function closePopupUI(popupOverlay) {
    if (!popupOverlay) return;

    const wasVisible =
        popupOverlay.hasAttribute('data-visible') ||
        popupOverlay.classList.contains('show');

    popupOverlay.removeAttribute('data-visible');
    popupOverlay.setAttribute('aria-hidden', 'true');

    const ModalClass = getBootstrapModalClass();
    if (ModalClass && popupOverlay.classList.contains('modal')) {
        const modalInstance = ModalClass.getInstance(popupOverlay);
        if (modalInstance && wasVisible) {
            modalInstance.hide();
        } else {
            popupOverlay.classList.remove('show');
            popupOverlay.style.display = 'none';
            restoreFocusedTrigger();
        }
        return;
    }

    popupOverlay.style.display = 'none';
    popupOverlay.removeEventListener('keydown', handlePopupKeydown);
    restoreFocusedTrigger();
    popupOverlay.dispatchEvent(new CustomEvent('popupClosed'));
}

function resolveSequenceSummaryElements() {
    const overlay = typeof dom.getSequenceSummaryPopupOverlay === 'function'
        ? dom.getSequenceSummaryPopupOverlay()
        : dom.sequenceSummaryPopupOverlay;
    const list = typeof dom.getSequenceSummaryList === 'function'
        ? dom.getSequenceSummaryList()
        : dom.sequenceSummaryList;
    return { overlay, list };
}

export function showSequenceSummaryUI(results, overallSuccess, sequenceName = "Séquence", overallDuration = null) {
    const { overlay, list } = resolveSequenceSummaryElements();
    if (!overlay || !list) {
        console.error("Éléments DOM pour la popup de résumé non trouvés!");
        return;
    }
    const summaryTitle = overlay.querySelector("h3");
    if (summaryTitle) summaryTitle.textContent = `Résumé : ${sequenceName}`;

    list.innerHTML = '';
    if (overallDuration && typeof overallDuration === 'string') {
        const totalItem = document.createElement('li');
        totalItem.className = 'list-group-item bg-transparent px-0 d-flex align-items-center justify-content-between fw-semibold';
        const safeDuration = DOMUpdateUtils.escapeHtml(overallDuration);
        totalItem.innerHTML = `<span class="d-inline-flex align-items-center gap-2"><i class="icon-base ti tabler-clock icon-18px text-primary"></i>Durée totale</span><span class="badge bg-label-primary font-monospace">${safeDuration}</span>`;
        list.appendChild(totalItem);
    }

    results.forEach(result => {
        const listItem = document.createElement('li');
        listItem.className = 'list-group-item bg-transparent px-0 d-flex align-items-center justify-content-between gap-2';
        const iconHtml = result.success
            ? '<i class="icon-base ti tabler-circle-check icon-18px text-success"></i>'
            : '<i class="icon-base ti tabler-circle-x icon-18px text-danger"></i>';
        const badgeHtml = result.success
            ? '<span class="badge bg-label-success">Succès</span>'
            : '<span class="badge bg-label-danger">Échec</span>';
        const safeName = DOMUpdateUtils.escapeHtml(String(result.name ?? ''));
        const safeDurationText = result.duration && result.duration !== "N/A"
            ? DOMUpdateUtils.escapeHtml(String(result.duration))
            : "";
        const durationHtml = safeDurationText
            ? `<small class="duration text-body-secondary font-monospace ms-2">${safeDurationText}</small>`
            : "";
        listItem.innerHTML = `<span class="d-inline-flex align-items-center gap-2">${iconHtml}<span>${safeName}</span>${durationHtml}</span>${badgeHtml}`;
        list.appendChild(listItem);
    });

    const overallStatusItem = document.createElement('li');
    overallStatusItem.className = 'list-group-item bg-transparent px-0 pt-3 fw-semibold d-flex align-items-center gap-2';
    const safeSequenceName = DOMUpdateUtils.escapeHtml(String(sequenceName ?? 'Séquence'));
    if (overallSuccess) {
        overallStatusItem.innerHTML = `<i class="icon-base ti tabler-sparkles icon-18px text-success"></i><span class="text-success">${safeSequenceName} terminée avec succès.</span>`;
    } else {
        overallStatusItem.innerHTML = `<i class="icon-base ti tabler-alert-triangle icon-18px text-danger"></i><span class="text-danger">${safeSequenceName} a rencontré une ou plusieurs erreurs.</span>`;
    }
    list.appendChild(overallStatusItem);
    openPopupUI(overlay);
}

export function showCustomSequenceConfirmUI() {
    const confirmList = typeof dom.getCustomSequenceConfirmList === 'function'
        ? dom.getCustomSequenceConfirmList()
        : dom.customSequenceConfirmList;

    if (!confirmList) {
        console.error('Élément DOM customSequenceConfirmList introuvable');
        return;
    }

    confirmList.innerHTML = '';
    const selectedStepsOrder = appState.getStateProperty('selectedStepsOrder') || [];
    selectedStepsOrder.forEach((stepKey, index) => {
        const stepElement = document.getElementById(`step-${stepKey}`);
        const stepName = stepElement ? stepElement.dataset.stepName : stepKey;
        const li = document.createElement('li');
        li.className = 'list-group-item bg-transparent px-0 d-flex align-items-center gap-2';
        const safeStepName = DOMUpdateUtils.escapeHtml(String(stepName ?? ''));
        li.innerHTML = `<span class="badge rounded-pill bg-label-warning order-prefix">${index + 1}</span><span>${safeStepName}</span>`;
        confirmList.appendChild(li);
    });
    const popupOverlay = typeof dom.getCustomSequenceConfirmPopupOverlay === 'function'
        ? dom.getCustomSequenceConfirmPopupOverlay()
        : dom.customSequenceConfirmPopupOverlay;
    openPopupUI(popupOverlay);
}
