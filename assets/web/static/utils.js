import { getNotificationsArea } from './domElements.js';

export function formatElapsedTime(startTime) {
    if (!startTime) return "";
    const now = new Date();
    let seconds = Math.floor((now - startTime) / 1000);
    let minutes = Math.floor(seconds / 60);
    let hours = Math.floor(minutes / 60);
    seconds %= 60;
    minutes %= 60;
    let timeStr = "";
    if (hours > 0) timeStr += `${hours}h `;
    if (minutes > 0 || hours > 0) timeStr += `${minutes}m `;
    timeStr += `${seconds}s`;
    return timeStr;
}

const TOAST_META = {
    info: { icon: 'tabler-info-circle', color: 'text-info', title: 'Information' },
    success: { icon: 'tabler-circle-check', color: 'text-success', title: 'Succès' },
    warning: { icon: 'tabler-alert-triangle', color: 'text-warning', title: 'Attention' },
    error: { icon: 'tabler-circle-x', color: 'text-danger', title: 'Erreur' }
};

export function showNotification(message, type = 'info', duration = 5000) {
    const notificationsArea = getNotificationsArea();
    if (!notificationsArea) return;

    const safeType = TOAST_META[type] ? type : 'info';
    const meta = TOAST_META[safeType];

    const toastEl = document.createElement('div');
    toastEl.className = `toast vuexy-toast toast-${safeType}`;
    toastEl.setAttribute('role', safeType === 'error' ? 'alert' : 'status');
    toastEl.setAttribute('aria-live', safeType === 'error' ? 'assertive' : 'polite');
    toastEl.setAttribute('aria-atomic', 'true');

    const headerEl = document.createElement('div');
    headerEl.className = 'toast-header py-2';

    const iconEl = document.createElement('i');
    iconEl.className = `icon-base ti ${meta.icon} icon-18px ${meta.color} me-2`;

    const titleEl = document.createElement('strong');
    titleEl.className = 'me-auto small';
    titleEl.textContent = meta.title;

    const closeBtn = document.createElement('button');
    closeBtn.type = 'button';
    closeBtn.className = 'btn-close';
    closeBtn.setAttribute('data-bs-dismiss', 'toast');
    closeBtn.setAttribute('aria-label', 'Fermer la notification');

    headerEl.appendChild(iconEl);
    headerEl.appendChild(titleEl);
    headerEl.appendChild(closeBtn);

    const bodyEl = document.createElement('div');
    bodyEl.className = 'toast-body pt-1 pb-2 small';
    bodyEl.textContent = String(message ?? '');

    toastEl.appendChild(headerEl);
    toastEl.appendChild(bodyEl);
    notificationsArea.appendChild(toastEl);

    const ToastClass = globalThis.bootstrap && typeof globalThis.bootstrap.Toast === 'function'
        ? globalThis.bootstrap.Toast
        : null;

    if (ToastClass) {
        const instance = ToastClass.getOrCreateInstance(toastEl, {
            autohide: true,
            delay: duration
        });
        // Bootstrap 5.3.5 n'empêche pas deux hide() concurrents : chacun
        // programme un callback de transition. Le premier déclenche
        // hidden.bs.toast et dispose l'instance (_element = null), puis le
        // second échoue sur this._element.classList. On bloque donc toute
        // fermeture supplémentaire pendant la transition en cours.
        let hiding = false;
        toastEl.addEventListener('hide.bs.toast', (event) => {
            if (hiding) {
                event.preventDefault();
                return;
            }
            hiding = true;
        });
        toastEl.addEventListener('hidden.bs.toast', () => {
            toastEl.remove();
            instance.dispose();
        }, { once: true });
        instance.show();
    } else {
        toastEl.classList.add('show');
        closeBtn.addEventListener('click', () => toastEl.remove());
        setTimeout(() => toastEl.remove(), duration);
    }
}

export async function ensureBrowserNotificationsPermission() {
    if (!('Notification' in window)) {
        console.warn('[Notifications] Browser does not support Notification API');
        return false;
    }
    if (Notification.permission === 'granted') return true;
    if (Notification.permission === 'denied') return false;
    try {
        const perm = await Notification.requestPermission();
        return perm === 'granted';
    } catch (e) {
        console.warn('[Notifications] Permission request failed:', e);
        return false;
    }
}

export async function sendBrowserNotification(title, body, options = {}) {
    try {
        const ok = await ensureBrowserNotificationsPermission();
        if (!ok) return false;
        const notif = new Notification(title || 'Notification', { body: body || '', ...options });
        setTimeout(() => notif && notif.close && notif.close(), 8000);
        return true;
    } catch (e) {
        console.debug('[Notifications] Fallback to UI banner due to error:', e);
        showNotification(`${title || 'Notification'}: ${body || ''}`, 'info');
        return false;
    }
}
