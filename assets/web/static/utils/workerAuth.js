// En-tête X-Worker-Token partagé par tous les appels API du frontend.
// Les routes de lecture et de mutation exigent ce jeton ; la page `/` le
// fournit via `<meta name="worker-token">`.

export function getWorkerToken() {
    const tokenEl = document.querySelector('meta[name="worker-token"]');
    return tokenEl ? (tokenEl.getAttribute('content') || '') : '';
}

export function withWorkerAuth(options = {}) {
    const headers = new Headers(options && options.headers ? options.headers : undefined);
    const token = getWorkerToken();
    if (token) {
        headers.set('X-Worker-Token', token);
    }
    return { ...options, headers };
}

export function authenticatedFetch(url, options = {}) {
    return fetch(url, withWorkerAuth(options));
}
