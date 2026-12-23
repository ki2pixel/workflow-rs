# API HTTP Rust (`workflow-server`)

**TL;DR** : `workflow-server` (Axum) écoute par défaut sur `127.0.0.1:5019` (D-089) et expose **16 routes** plus `/static` et `/sound-design`. Toutes les routes sauf la page `/` et les assets statiques (`/static/*`, `/sound-design/*`, `/favicon.ico`) exigent l'en-tête `X-Worker-Token`. Pour l'historique des routes Flask/Gunicorn (`:5003`) non portées, voir `docs/architecture/CONTRAT-ENVIRONNEMENT.md`.

## Le problème adressé

`docs/architecture/CONTRAT-ENVIRONNEMENT.md` mélange le cahier des charges historique Python (Gunicorn, `:5003`, routes `/api/cache/*`, `/api/stats/*`, `/api/audio/*`) et les notes de portage. Ce document décrit uniquement le routeur Rust réel défini dans `crates/workflow-server/src/http.rs`.

## Authentification et en-têtes de sécurité

### `X-Worker-Token`

Comparaison en temps constant (`subtle::ConstantTimeEq`) sur `server.worker_token` (injecté dans `<meta name="worker-token">` de la page `/`). Toutes les routes hors page `/` et assets statiques l'exigent ; le frontend l'attache via `assets/web/static/utils/workerAuth.js`. En accès distant, la page `/` elle-même doit être protégée par un reverse proxy authentifiant (`server.reverse_proxy_auth = true` avec `server.allow_remote = true`).

| Cas | Code HTTP | Corps JSON |
| --- | --- | --- |
| Token serveur vide | `500` | `{"error": "Authentication not configured"}` |
| En-tête `X-Worker-Token` absent | `401` | `{"error": "Missing authentication token"}` |
| Valeur invalide | `401` | `{"error": "Invalid authentication token"}` |

### En-têtes ajoutés à toutes les réponses

- `Content-Security-Policy` : `default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; connect-src 'self'; font-src 'self' data:; frame-ancestors 'none'; base-uri 'self'; form-action 'self'` (sans `'unsafe-inline'`)
- `X-Content-Type-Options: nosniff`
- `X-Frame-Options: DENY`
- `Referrer-Policy: no-referrer`
- `Permissions-Policy: camera=(), microphone=(), geolocation=()`
- Sur `/static/*` : `Cache-Control: no-store, no-cache, must-revalidate, max-age=0` et `Pragma: no-cache` (évite la réutilisation d'anciens modules ES importés sans query string de cache-busting).

## Table des routes

### Interface et fichiers statiques

| Méthode | Chemin | Auth | Comportement |
| --- | --- | --- | --- |
| `GET` | `/` | non | Rend `assets/web/templates/index_new.html` via Minijinja (`no-store`) |
| `GET` | `/favicon.ico` | non | `204 No Content` |
| `GET` | `/static/*` | non | `ServeDir` sur `server.frontend_dir` (`no-store`) |
| `GET` | `/sound-design/*` | non | `ServeDir` sur `server.sound_design_dir` (404 si absent/hors racine, cf. D-025) |

### Orchestration du pipeline

| Méthode | Chemin | Auth | Réponse nominale | Erreurs notables |
| --- | --- | --- | --- | --- |
| `POST` | `/run/{step}` | oui | `202 {"status":"initiated","message":"Lancement de: ..."}` | `404` étape inconnue ; conflit si déjà active / séquence en cours |
| `POST` | `/run_custom_sequence` | oui | `202 {"status":"initiated","message":"Séquence personnalisée lancée avec N étapes."}` | `400` corps invalide, liste vide, doublon ou étape invalide (`{"status":"error","message":"Invalid steps list"}`) ; `409` conflit |
| `GET` | `/status/{step}` | oui | `200` statut détaillé **avec** `log` (`no-store`) | `404 {"status":"error","message":"Étape inconnue"}` |
| `GET` | `/api/step_status/{step}` | oui | `200` statut **sans** `log` (`no-store`) | `404 {"error":"Étape inconnue"}` |
| `POST` | `/stop/{step}` | oui | `200 {"status":"success","message":"Step '...' stopped successfully"}` | `200 {"status":"error","message":"Step '...' is not running"}` si inactive (parité legacy) ; `404` inconnue |
| `POST` | `/cancel/{step}` | oui | `200 {"status":"success",...}` | `400` étape inconnue ; erreur serveur typée si non active |
| `GET` | `/sequence/status` | oui | `200` état de la séquence (`no-store`) | — |
| `POST` | `/sequence/stop` | oui | `200 {"status":"success","message":"Sequence stopped. Stopped steps: current"}` | erreur serveur si aucune séquence active |
| `GET` | `/get_specific_log/{step}/{index}` | oui | `200 {"content","error","path","type","lines_requested"}` | `404` étape ou index invalide ; chemins confinés sous `paths.logs` |

`{step}` accepte `STEP1` à `STEP8` (insensible à la casse). Le corps attendu par `POST /run_custom_sequence` est `{"steps": ["STEP1", "STEP2", ...]}`. La liste doit être non vide et sans doublon (après normalisation de casse) ; sinon la requête est refusée en `400` avant toute mutation de l'état.

### Santé, monitoring et ingestion

| Méthode | Chemin | Auth | Réponse |
| --- | --- | --- | --- |
| `GET` | `/api/ping` | oui | `200 {"status":"pong","worker_type":"ubuntu_new","runtime":"rust"}` |
| `GET` | `/api/system_monitor` | oui | Snapshot CPU, RAM, GPU, disque, `timestamp`, `snapshot_age_s` |
| `GET` | `/api/csv_downloads_status` | oui | Liste des téléchargements actifs et des 20 derniers terminés (`no-store`) |
| `GET` | `/api/csv_monitor_status` | oui | État du moniteur webhook, 20 derniers échecs, compteur, statut webhook (`no-store`) |
| `POST` | `/api/performance/frontend` | oui | `200 {"status":"ok"}` (accusé de réception léger) |

## Formes de réponse clés

### Statut d'étape (`GET /status/{step}` et `/api/step_status/{step}`)

```json
{
  "step": "STEP3",
  "display_name": "3. Analyse audio",
  "status": "idle",
  "is_stopping": false,
  "return_code": null,
  "progress_current": 0,
  "progress_total": 0,
  "progress_current_fractional": null,
  "progress_text": "",
  "progress_phase": null,
  "duration_str": null,
  "is_any_sequence_running": false,
  "log": []
}
```

Le champ `log` est omis sur `/api/step_status/{step}` et présent sur `/status/{step}`. `progress_phase` vaut par exemple `"post"` pendant le post-traitement A5/A6/A7 qui prolonge STEP8.

### Statut de séquence (`GET /sequence/status`)

```json
{
  "is_running": false,
  "current_step": null,
  "progress": { "current": 0, "total": 8 },
  "last_outcome": null
}
```

### Snapshot système (`GET /api/system_monitor`)

```json
{
  "cpu_percent": 12.5,
  "memory": { "percent": 31.2, "used_gb": 19.9, "total_gb": 64.0, "available_gb": 44.1 },
  "gpu": { ... },
  "disk": { "percent": 42.0, "used_gb": 420.0, "total_gb": 1000.0, "free_gb": 580.0 },
  "timestamp": "2026-12-22T20:00:00.000Z",
  "snapshot_age_s": 0.0
}
```

Le relevé GPU (`nvidia-smi`) est exécuté avec un timeout de 2 s et mis en cache 5 s ; le statut du moniteur webhook (`/api/csv_monitor_status`) lit SQLite dans `spawn_blocking` pour ne pas bloquer les workers Axum.

## Routes legacy volontairement absentes

Les routes suivantes du serveur Python historique n'ont jamais été portées et ont disparu avec l'archive (D-015, D-086) : `/api/system/diagnostics`, `/api/performance/metrics`, `/api/performance/reset`, `/api/cache/*`, `/api/stats/*`, `/api/audio/{lemonfox,deepinfra}`, `/get_specific_log_test/*`, `/test-sound` et `/test-slideshow-fixes`.

## Règle d'or

**Deux formes d'erreur coexistent par compatibilité frontend** : `status_error` (`{"status":"error","message":...}`) sur les routes `/run`, `/stop`, `/cancel`, `/status`, `/sequence`, et `raw_error` (`{"error":...}`) sur `authorize()` et les routes `/api/*` + `/get_specific_log`. Ne les unifie pas sans mettre à jour `assets/web/static/apiService.js`.

## Références

- Implémentation : `crates/workflow-server/src/http.rs`, `state.rs`, `catalog.rs`
- Exposition derrière Nginx : `docs/exploitation/SWITCH-PUBLIC.md`
- Contrat historique de parité : `docs/architecture/CONTRAT-ENVIRONNEMENT.md`
