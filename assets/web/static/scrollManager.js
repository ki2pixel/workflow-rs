/**
 * Scroll Manager Module
 * Handles automatic scrolling to active workflow steps with smooth animations
 * and intelligent viewport positioning under the sticky Vuexy navbar.
 */

import * as dom from './domElements.js';
import { appState } from './state/AppState.js';

const SCROLL_CONFIG = {
    behavior: 'smooth',
    block: 'center',
    inline: 'nearest',
    topOffset: 100,
    minScrollDistance: 50,
    scrollDelay: 150,
    topbarHeight: 74,
    bottomMargin: 40
};

function getEffectiveTopbarHeight() {
    const topbar = typeof dom.getTopbarAffix === 'function' ? dom.getTopbarAffix() : document.getElementById('topbar-affix');
    if (topbar && typeof topbar.getBoundingClientRect === 'function') {
        const measured = Math.round(topbar.getBoundingClientRect().height);
        if (measured > 0) return measured;
    }
    return SCROLL_CONFIG.topbarHeight;
}

function calculateOptimalScrollPosition(element) {
    if (!element) return 0;

    const rect = element.getBoundingClientRect();
    const currentScrollTop = globalThis.pageYOffset || document.documentElement.scrollTop;
    const windowHeight = globalThis.innerHeight || document.documentElement.clientHeight;
    const topbarHeight = getEffectiveTopbarHeight();

    const effectiveViewportHeight = windowHeight - topbarHeight - SCROLL_CONFIG.bottomMargin;
    const elementTop = rect.top + currentScrollTop;
    const elementHeight = rect.height;

    const viewportCenter = topbarHeight + (effectiveViewportHeight / 2);
    const targetScrollTop = elementTop + (elementHeight / 2) - viewportCenter;

    return Math.max(0, targetScrollTop);
}

function prefersReducedMotion() {
    return typeof globalThis.matchMedia === 'function' &&
        globalThis.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

function scrollToElement(element, options = {}) {
    if (!element) {
        console.warn('[SCROLL] No element provided for scrolling');
        return;
    }

    const config = { ...SCROLL_CONFIG, ...options };
    const behavior = (config.behavior === 'smooth' && !prefersReducedMotion()) ? 'smooth' : 'auto';
    const targetScrollTop = calculateOptimalScrollPosition(element);
    globalThis.scrollTo({
        top: targetScrollTop,
        behavior
    });
}

export function scrollToActiveStep(stepKey, options = {}) {
    if (!stepKey) return;

    const stepElement = document.getElementById(`step-${stepKey}`);
    if (!stepElement) return;

    const config = { ...SCROLL_CONFIG, ...options };
    setTimeout(() => {
        scrollToElement(stepElement, config);
    }, config.scrollDelay);
}

export function scrollToStepImmediate(stepKey, options = {}) {
    if (!stepKey) return;

    const stepElement = document.getElementById(`step-${stepKey}`);
    if (!stepElement) return;

    scrollToElement(stepElement, { ...SCROLL_CONFIG, ...options });
}

export function isAutoScrollEnabled() {
    const userPreference = appState.getStateProperty('ui.autoScroll');
    if (typeof userPreference === 'boolean') {
        return userPreference;
    }

    const wrapper = typeof dom.getWorkflowWrapper === 'function' ? dom.getWorkflowWrapper() : document.getElementById('workflow-wrapper');
    const isLogsActive = wrapper && wrapper.classList.contains('logs-active');
    return isLogsActive;
}

export function setAutoScrollEnabled(enabled) {
    const currentUI = appState.getStateProperty('ui') || {};
    appState.setState({ ui: { ...currentUI, autoScroll: !!enabled } }, 'setAutoScrollEnabled');
}

export function isSequenceAutoScrollEnabled() {
    const sequencePreference = appState.getStateProperty('ui.sequenceAutoScroll');
    if (typeof sequencePreference === 'boolean') {
        return sequencePreference;
    }
    return true;
}

export function setSequenceAutoScrollEnabled(enabled) {
    const currentUI = appState.getStateProperty('ui') || {};
    appState.setState({ ui: { ...currentUI, sequenceAutoScroll: !!enabled } }, 'setSequenceAutoScrollEnabled');
}

export { SCROLL_CONFIG };
