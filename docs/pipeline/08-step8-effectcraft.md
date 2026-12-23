# STEP8 — Génération des projets EffectCraft

**TL;DR** : STEP8 pilote `assets/effectcraft/MediaSolution.jsx` en headless via `effectcraft-cli` (`>= 0.13`, `0.27.0` installé) pour générer les projets bruts `<stem>_9x16.ecproj`, puis enchaîne automatiquement le post-traitement A5/A6/A7 (`--no-post` pour le désactiver).

## Le problème du gate scripting headless

`effectcraft-cli script <driver>` démarre avec `scripting.allowScriptsWriteFiles = false` et refuse qu'un script s'auto-octroie ce droit. Le wrapper contourne proprement ce blocage en une seule session CLI sans modifier les préférences globales :

```sh
effectcraft-cli --empty --json run \
  prefs.set '{"key":"scripting.allowScriptsWriteFiles","value":true}' \
  file.runScript '{"path":"<driver.jsx>"}'
```

`file.runScript` bufferise stdout : le driver installe donc un tee sur `$.writeln` vers `logs/step8/drivers/step8_progress_<timestamp>.log`. Un thread Rust suit ce fichier par offset (`File::seek` + lecture des octets ajoutés, remise à zéro si le fichier est tronqué) pour relayer les marqueurs `MS_BATCH_*` au serveur sans relire tout le fichier à chaque cycle. La déduplication tail/payload consomme une occurrence exacte par ligne (plafonnée en nombre de lignes distinctes) afin de préserver les lignes légitimes répétées.

## Rôle et invariants

- **Sélection des dossiers** : lit le manifeste STEP7 le plus récent sous `logs/step7/` ou les dossiers explicites `--folder` (répétable).
- **Driver autonome** : concatène `MediaSolution.jsx` et un appel `runBatch(..., null, 0)`, puis purge séparément les anciens drivers `.jsx` et journaux de progression `.log` au-delà de `max_drivers_kept` (10) chacun.
- **Tolérance aux `%` non encodés (D-081)** : `safeDecodeURI` protège la recherche de CSV dans `MediaSolution.jsx` ; si `file.runScript` (étape 1) échoue, STEP8 écrit quand même `step8_run_*.json` avec `MS_BATCH_RESULT` (l'étape 0 `prefs.set` reste bloquante).
- **Bypass direct** :
  - `archive_only_prefixes` (`W9 - LPHDF`) : ignorée par son nom (aucun `.ecproj` produit, même hors profil) ;
  - `template_prefixes` (`M6 - SDM - `, `SDM - `) ou mission SDM unique (D-080/D-090) : construction directe sans panel.
- **Annulation et timeout** : groupe de processus dédié (`SIGTERM`, attente 5 s, puis `SIGKILL`). Un signal reçu juste après le lancement du CLI est escaladé sans `std::process::exit` : le rapport STEP8 est toujours écrit et le code de sortie vaut `143` sur arrêt externe (`interrupted: true`), `124` (rapport `timed_out: true`) à l'expiration de `timeout_s` (14 400 s par défaut ; `0` désactive). Une interruption reçue avant ou pendant le post-traitement force aussi le code `143` et un rapport en échec.
- **Enchaînement post-STEP8** : après succès, lance A5/A6/A7 pour produire `<stem>_9x16_assist.ecproj` sans jamais modifier le brut (`docs/pipeline/09-post-step8.md`).

## Progression temps réel

| Phase | Marqueurs émis sur stdout | Effet serveur / UI |
| --- | --- | --- |
| Génération brut | `MS_BATCH_TOTAL`, `MS_BATCH_PROGRESS`, `MS_BATCH_OK`, `MS_BATCH_FAIL`, `MS_BATCH_END`, `MS_BATCH_RESULT` | Progression STEP8 standard |
| Post-traitement | `POST_TOTAL`, `POST_CURRENT`, `POST_PROGRESS`, `POST_DONE` | Ajoute les projets au total, `progress_phase = "post"` |

## Configuration TOML (`[steps.step8]`)

```toml
[steps.step8]
timeout_s = 14400
cli = "effectcraft-cli"
panel_jsx = "assets/effectcraft/MediaSolution.jsx"
panel_config = "assets/effectcraft/mediasolution_ec.json"
docs_subfolder = "docs"
max_drivers_kept = 10
```

Les paramètres du post-traitement et du bypass vivent dans `[steps.step8.post]` (voir `docs/pipeline/09-post-step8.md`).

## Commandes

```sh
# Générer le driver et afficher les dossiers sans lancer EffectCraft
./target/release/workflow-cli step8 run --dry-run

# Run isolé sur un dossier projet, sans post ni email
./target/release/workflow-cli step8 run --folder /tmp/projet --no-post --no-email

# Run avec timeout explicite et sans insertion des calques A7
./target/release/workflow-cli step8 run --folder /tmp/projet --timeout-s 3600 --no-mission-overlay
```

## Limites connues

- Requiert `effectcraft-cli >= 0.13` (`0.27.0` sur la machine de référence).
- La gestion du timeout/arrêt de groupe est validée sous Linux ; la branche Windows (`taskkill /T /F`) n'est pas validée (D-022).
- `step8 run` écrit `POST_*` sur `stdout` pour conserver l'ordre avec `MS_BATCH_*` ; `post run` seul les écrit sur `stderr`.

## Références

- Code : `crates/workflow-steps/src/step8.rs` et `assets/effectcraft/MediaSolution.jsx`
- Bilan de lot et correctif `URIError` : `docs/lots/LOT-1-STEP8.md`
- Post-traitement enchaîné : `docs/pipeline/09-post-step8.md`
