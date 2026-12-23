# STEP7 — Finalisation et archivage

**TL;DR** : STEP7 sélectionne les projets prêts, archive les analyses par SHA-256 de la vidéo sous `runtime/archives/`, publie le projet vers `/mnt/cache` en normalisant `docs/`, écrit le manifeste lu par STEP8, puis supprime la source par défaut (`--no-delete` pour la conserver).

## Rôle et invariants

- **Modes de sélection** : `lenient` (défaut), `strict` ou `videos`. Les projets découverts sont triés par chemin pour un manifeste et un enchaînement STEP8 déterministes.
- **Archivage SHA-256** : écrit `archives/<projet> <UTC>/<sha256>/<stem>_{scenes.csv,audio.json,tracking.json}` et `metadata.json` ; `details.copied` et `metadata.json` reflètent les copies effectives (échec partiel = `false`).
- **Garde `ARCHIVES_DIR`** : un projet situé sous `paths.archives` est refusé avant tout archivage, copie ou publication, sans effet de bord.
- **Publication et normalisation** : copie le projet vers `paths.finalized` (`/mnt/cache` par défaut) et normalise les médias, CSV et JSON d'analyse sous `docs/`, y compris `<stem>_ae.json`.
- **Manifeste STEP7** : `logs/step7/finalized_projects_<timestamp>.json`, écrit via `write_atomic` (temp + `sync_all` + `rename` + fsync parent).
- **Sécurité symlinks** : tout lien symbolique dans l'arborescence source est refusé (`symlink interdit pendant la finalisation STEP7`).
- **Bypass direct (`--direct` ou `steps.step8.post.direct = true`)** : pour les vidéos `template_prefixes` (SDM) et `archive_only_prefixes` (LPHDF) au profil 1920×1080 / 25 fps / H.264, STEP7 synthétise un `_scenes.csv` mono-segment et l'archive sans attendre STEP2–STEP6.
- **Suppression destructive conditionnée** : sans `--no-delete` (ou `delete_source = false`), STEP7 supprime le dossier source après publication seulement si l'archivage et l'écriture des CSV synthétiques ont tous réussi ; sinon la source est conservée et un avertissement est journalisé.

## Entrées et sorties

| Sens | Chemin | Détails |
| --- | --- | --- |
| Entrée | `paths.projects` (`runtime/projets_extraits/`) | Surchargeable par `--work-dir` ou `--project` |
| Archives | `paths.archives` (`runtime/archives/`) | Analyses indexées par SHA-256 |
| Sortie finale | `paths.finalized` (`/mnt/cache`) | Jamais supprimée automatiquement par `retention` |
| Manifeste | `paths.logs/step7/finalized_projects_<timestamp>.json` | Entrée par défaut de STEP8 |

## Configuration TOML (`[steps.step7]`)

```toml
[steps.step7]
cleanup_threshold_hours = 48
mode = "lenient"
restore_archives = false
delete_source = true
timeout_s = 14400
```

## Commandes

```sh
# Inventaire lecture seule (toujours commencer par là)
./target/release/workflow-cli step7 finalize --dry-run

# Test isolé (aucune écriture dans /mnt/cache, source conservée)
./target/release/workflow-cli step7 finalize --no-delete \
  --work-dir /tmp/work --output-dir /tmp/out \
  --archives-dir /tmp/archives --logs-dir /tmp/logs

# Production avec bypass direct SDM/LPHDF
./target/release/workflow-cli step7 finalize --direct
```

Options utiles : `--mode lenient|strict|videos`, `--project <nom>`, `--restore-archives`, `--no-delete`, `--dry-run`, `--direct`.

## Limites connues

- Le warning Python « média préservé uniquement » n'est pas repris : les `.mov` sont copiés tels quels.
- `retention` s'appuie sur `steps.step7.cleanup_threshold_hours` (48 h) pour détecter les projets sources orphelins, mais ne touche jamais `/mnt/cache`.

## Références

- Code : `crates/workflow-steps/src/step7.rs` et `template.rs`
- Bilan de lot et validation : `docs/lots/LOT-1-STEP7.md`
