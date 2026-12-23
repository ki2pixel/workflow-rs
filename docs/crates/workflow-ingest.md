# `workflow-ingest` — Webhook, téléchargements et emails

**TL;DR** : `workflow-ingest` est l'unique implémentation du moniteur webhook, de la normalisation d'URL, de l'historique SQLite (`download_history.sqlite3`), des téléchargements reprenables R2/Dropbox et du client `email_proxy.php` (base séparée `email_missions.sqlite3`).

## Organisation interne

| Module (`crates/workflow-ingest/src/`) | Responsabilité |
| --- | --- |
| `service.rs` | `IngestionService`, `validate_monitor_startup`, cycle de vie du `MonitorHandle` et JSON exposés au serveur |
| `monitor.rs` | Boucle périodique (`interval_s = 15`), planification (`plan_downloads`), concurrence bornée (`max_concurrent = 4`), repli R2 → Dropbox |
| `webhook.rs` | `WebhookClient` (cache `cache_ttl_s = 60`, 3 tentatives, backoff), accepte les schémas `source_url`/`r2_url` et `url` |
| `url.rs` | Normalisation d'URL (entités HTML, `amp%3B`, crochets IPv6 conservés, `%3B`/`%26` de valeur préservés, schéma/hôte en minuscules, tri des query params, déduplication Dropbox `dl=1`) |
| `history.rs` | `HistoryRepository` (`WAL`, `busy_timeout`), tables `download_history` et `download_failures`, échecs horodatés en UTC RFC 3339 (lecture rétrocompatible des timestamps locaux naïfs), cooldown exponentiel en UTC (`cooldown_max_s = 3600`) |
| `download.rs` | `Downloader` : sonde `HEAD`, `.part` + `Range`, validation ZIP/taille/HTML, anti-SSRF (`allow_private_hosts = false`), types `ErrorKind` |
| `tracker.rs` | `DownloadTracker` en mémoire (actifs + 20 derniers terminés ; l'URL de repli est suivie pour la déduplication sans champ JSON supplémentaire) |
| `email.rs` | `EmailProxyClient`, `EmailMissionStore` (`email_missions.sqlite3`), sync incrémental borné, purge transactionnelle, import `.eml` (MIME imbriqué, paramètres `boundary`/`charset` insensibles à la casse, conversion UTF-8/Latin-1/Windows-1252), `mission_for_video` |
| `http_safety.rs` | Garde-fous partagés téléchargeur / emails : `PublicOnlyResolver`, validation des IP littérales et redirections bornées (3 sauts) |
| `error.rs` | Erreurs typées `IngestError` |

## Deux bases SQLite distinctes (jamais fusionnées)

- **`runtime/download_history.sqlite3`** : historique des archives téléchargées et échecs/cooldown. `require_history = true` interdit de démarrer le moniteur sur une base vide (D-021).
- **`runtime/email_missions.sqlite3`** : cache des missions client issues de `email_proxy.php` (`retention_days = 90`, `require_media_solution = true`). Indépendant du webhook vidéo. `email_proxy.db` vide ou relatif est dérivé sous `paths.base` ; un chemin explicite hors base est refusé par l'isolation. La purge de rétention sélectionne `id`/`received_at` sur toute la table et supprime par transaction, sans limite à 10 000 lignes ni reparse des corps.

## Sécurité et robustesse

- **Anti-SSRF** : `validate_request_url`, `PublicOnlyResolver` et `redirect_policy` (3 redirections maximum) bloquent adresses privées, loopback, link-local et non spécifiées lorsque `allow_private_hosts = false` (validation sur chaque saut, classée `Auth`). `EmailProxyClient` applique les mêmes garde-fous en production et plafonne chaque réponse JSON à 4 Mio.
- **Proxy email dégradé** : `EmailProxyClient::sync` applique une deadline globale de 15 s et un coupe-circuit après 3 timeouts consécutifs ; le cache TTL d'`index()` est clé par limite demandée (une requête `limit = 50` ne réutilise pas un cache `limit = 5`).
- **Reprise `.part` + `Range`** : un `416` purge le partiel et recommence ; un `200` qui ignore `Range` tronque au lieu de concaténer ; un `Content-Range` incohérent ou un `InvalidPayload` sur reprise purge le partiel et retente depuis zéro.
- **Concurrence et plafond** : réservation atomique destination/`.part` par processus et plafond d'octets `max_download_bytes` (32 Gio par défaut) qui purge le partiel et renvoie `too_large`.
- **Validation des payloads** : rejette pages HTML/JSON/XML servies en `200`, impose `min_zip_bytes` (1 Mo) et teste la lisibilité ZIP (`validate_zip = true`).
- **Échecs et repli** : écriture en historique uniquement après succès ; un échec R2 suivi d'un succès Dropbox remet l'erreur finale à `null` avec message de repli explicite (D-020). Un repli Dropbox tenté en premier parce que R2 était historiquement absent ne produit le message de repli que s'il réussit réellement ; si R2 réussit ensuite, aucun repli n'est annoncé.
- **Persistance non bloquante** : les lectures/écritures SQLite du moniteur et du worker de téléchargement (y compris `dry_run` et enregistrement des échecs) passent par `tokio::task::spawn_blocking`, et `sync_parent` de `finalize_download` est déporté de la même façon. `service.rs`, `tracker.rs` et `webhook.rs` utilisent `parking_lot::Mutex` (sans empoisonnement).

## Configuration TOML

- `[webhook]` : `enabled`, `require_history`, `url`, `timeout_s`, `cache_ttl_s`, `interval_s`, `dry_run`.
- `[download]` : `allow_private_hosts`, `connect_timeout_s`, `chunk_timeout_s`, `probe_timeout_s`, `max_attempts`, `backoff_s`, `progress_min_interval_s`, `min_zip_bytes`, `validate_zip`, `cooldown_max_s`, `max_concurrent`, `max_download_bytes`.
- `[email_proxy]` : `enabled`, `url`, `timeout_s`, `cache_ttl_s`, `index_limit`, `db`, `retention_days`, `require_media_solution`.

## Commandes de diagnostic

```sh
./target/release/workflow-cli webhook probe --plan
./target/release/workflow-cli history stats
./target/release/workflow-cli history audit
./target/release/workflow-cli email sync --dry-run
./target/release/workflow-cli download --url 'https://...' --output-dir /tmp/check
```

## Références

- Bilan ingestion : `docs/lots/LOT-8-INGESTION.md`
- Contrat API email : `docs/architecture/CONTRAT-EMAIL-PROXY.md`
- Post-traitement A7 : `docs/pipeline/09-post-step8.md`
- Écarts assumés : D-018, D-019, D-020, D-021 (`parity/DRIFT.md`)
