# STEP1 — Extraction et normalisation

**TL;DR** : STEP1 scanne un dossier source sans récursion, extrait les archives ZIP/RAR/TAR avec validation anti-traversée de chemin, place les médias sous `<projet>/docs/`, puis normalise les vidéos non préservées en MP4 / H.264 / progressif / **1920×1080** / 25 fps (D-088).

## Le problème adressé

Les archives clients arrivent avec des noms arbitraires, des flux parfois entrelacés (1080i, que EffectCraft rend en noir), des résolutions hétérogènes (4K ou 720p) ou des `.mov` à couche alpha qu'il ne faut surtout pas ré-encoder. STEP1 sécurise l'extraction et fige un profil vidéo uniforme pour tout l'aval.

## Invariants et sécurité

- **Scan non récursif** : détecte `.zip`, `.zipx`, `.rar`, `.tgz`, `.7z`, `.tar` contenant `steps.filter.keyword` (défaut `Camille`). `.7z` est détecté puis refusé comme format non supporté.
- **Quirk assumé (D-016)** : les suffixes composés `.tar.gz`, `.tar.bz2`, `.tar.xz` ne sont pas sélectionnés par le scan (reproduction de `Path.suffix` Python), bien que l'extraction TAR compressée existe au niveau module.
- **Assainissement (`FilenameSanitizer`)** : normalisation NFKC, suppression de `.`, `..`, NUL et caractères de contrôle, remplacement de `<>:"|?*`, préfixe `safe_` sur les noms réservés Windows, limites 255 octets UTF-8/composant (troncature sur frontière de caractère) et 4 096/chemin.
- **Budgets anti-zip-bomb** : `max_extracted_bytes` (100 Gio par défaut) et `max_compression_ratio` (200 par défaut). Tout dépassement supprime le `_temp_*` et laisse l'archive en place ; `unrar` est tué (PID et groupe) avant l'attente.
- **Liens TAR** : les dossiers TAR normaux sont ignorés sans alerte ; symlinks, hardlinks et périphériques ignorés sont comptés comme alertes de sécurité.
- **Verrou matériel** : `HardwareLock` n'est acquis qu'au moment de normaliser une archive extraite (jamais pendant l'extraction CPU/disque). En cas d'échec du verrou, le projet fraîchement extrait est nettoyé et l'archive reste non marquée et non supprimée.
- **Arrêt propre** : `ffmpeg` et `unrar` tournent dans leur propre groupe de processus et sont suivis par `process::ChildGuard` ; sur `SIGTERM`/`SIGINT`, un thread dédié envoie `SIGTERM` au groupe, attend 5 s, puis escalade en `SIGKILL`.
- **Profil de normalisation (D-088)** : exactement `1920×1080` (constantes en dur dans `normalize.rs`), progressif (`yadif`), 25 fps, H.264, `yuv420p`, `scale=1920:1080:flags=lanczos` en passe unique GPU puis repli CPU. Le fichier temporaire est unique par source (extension d’origine, PID et séquence atomique) ; le repli CPU n’est déclenché que sur un échec d’encodage GPU, jamais sur une collision de nom.
- **`.mov` préservés** : les `.mov` à couche alpha et ceux listés dans `preserved_mov_names` (`["m6+.mov"]`) restent intacts (D-010). Si `ffprobe` ne renvoie pas de `pix_fmt`, le `.mov` est préservé par précaution.

## Entrées et sorties

| Sens | Chemin | Détails |
| --- | --- | --- |
| Entrée | `steps.step1.source_dir` | Omis dans `config/config.toml` → dérivé de `paths.downloads` (`runtime/downloads/`) |
| État | `runtime/logs/step1/processed_archives.txt` | Liste mensuelle des chemins canoniques traités (sauvegarde + marqueur `.last_reset` au changement de mois) |
| Sortie | `runtime/projets_extraits/<projet>/docs/` | Contenu extrait aplati (sans `__MACOSX`), vidéos normalisées |
| Logs | `runtime/logs/step1/extract_archives_*.log` | Trace complète d'extraction et de normalisation |

## Configuration TOML (`[steps.step1]`)

```toml
[steps.step1]
normalize = true
fps = 25
use_gpu = true
crf = 28
gpu_workers = 3
delete_archive = true
timeout_s = 14400
max_extracted_bytes = 107374182400
max_compression_ratio = 200
skip_preserved_mov = true
preserved_mov_names = ["m6+.mov"]
```

`steps.step1.source_dir` doit rester égal à `paths.downloads` quand `webhook.enabled = true`, sinon le serveur refuse de démarrer le moniteur.

## Commandes

```sh
# Extraction + normalisation (attention : supprime les archives par défaut, pas de dry-run)
workflow-cli step1 run --source-dir /tmp/src --keep-archives

# Rattrapage normalisation sur des projets déjà extraits (sélectionne aussi 4K/720p sans --force)
workflow-cli step1 normalize-only [--force]
```

## Attention et limites

- **Pas de mode dry-run** sur `step1 run` : toujours passer `--source-dir` isolé et `--keep-archives` pour un essai.
- Les dimensions manquantes dans `ffprobe` produisent une erreur explicite (jamais de passage silencieux).
- `step1 normalize-only` émet un avertissement si des artefacts aval (`.csv`, `_audio.json`, `_tracking.json`) existent déjà à côté d'une vidéo redimensionnée.
- Nécessite `unrar` pour les archives `.rar`.

## Références

- Code : `crates/workflow-steps/src/step1/{mod,archive,normalize,sanitize}.rs`
- Bilan de lot et mesures : `docs/lots/LOT-6-STEP1.md`
- Décisions : D-010, D-014, D-016, D-088 (`parity/DRIFT.md`, `memory-bank/decisionLog.md`)
