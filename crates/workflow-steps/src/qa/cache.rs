//! Empreinte de cache du contrôle QA.
//!
//! Un `qa.json` n'est réutilisé que si l'export, le projet, les modèles et les
//! options qui changent le résultat sont identiques. L'empreinte est un
//! SHA-256 d'une chaîne canonique : elle ne dépend ni du chemin de sortie ni de
//! l'horloge. Le hash complet de l'export est déjà calculé pour `qa.json` ;
//! les hashes projet/modèles sont relus à chaque décision de cache.

use crate::post::detect;
use crate::qa::model::{Stage0Thresholds, QA_SCHEMA_VERSION};
use crate::qa::{face, ocr, QaOptions};
use crate::vision::dino;
use crate::vision::source_logo::{resolve_reference_path, SourceLogoCatalog, CATALOG_FILENAME};
use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// À incrémenter dès qu'un changement de code modifie les résultats pour les
/// mêmes export, projet, modèles et options (préprocessing OCR, seuils…).
const CACHE_VERSION: u32 = 13;

/// Empreinte complète : hash de l'export puis empreinte des autres entrées.
pub fn fingerprint(video: &Path, project: Option<&Path>, options: &QaOptions) -> Result<String> {
    let export_sha256 = detect::sha256_file(video)
        .with_context(|| format!("hachage SHA-256 de {}", video.display()))?;
    fingerprint_from_export_with_video(Some(video), &export_sha256, project, options)
}

/// Variante utilisée par `run_qa`, qui a déjà hashé l'export.
pub fn fingerprint_from_export(
    export_sha256: &str,
    project: Option<&Path>,
    options: &QaOptions,
) -> Result<String> {
    fingerprint_from_export_with_video(None, export_sha256, project, options)
}

/// Variante avec le chemin de la vidéo, nécessaire pour retrouver un sidecar
/// de mission placé dans `<dossier_video>/docs/`.
pub fn fingerprint_from_export_with_video(
    video: Option<&Path>,
    export_sha256: &str,
    project: Option<&Path>,
    options: &QaOptions,
) -> Result<String> {
    let project_hash = match project {
        Some(path) => detect::sha256_file(path)
            .with_context(|| format!("hachage SHA-256 de {}", path.display()))?,
        None => "none".to_string(),
    };
    let mission_sidecar_hash = mission_sidecar_hash(video, project, options)?;
    let thresholds = Stage0Thresholds::default();
    let canonical = format!(
        "cache_version={CACHE_VERSION}\n\
         schema={QA_SCHEMA_VERSION}\n\
         export={export_sha256}\n\
         project={project_hash}\n\
         mission_sidecar={mission_sidecar_hash}\n\
         model.det={}\n\
         model.rec={}\n\
         model.face={}\n\
         model.dino={}\n\
         model.probe={}\n\
         per_segment={}\n\
         ocr={}\n\
         logo={}\n\
         logo_visual={}\n\
         face={}\n\
         source_logo={}\n\
         source_logo_visual={}\n\
         source_logo_catalog={}\n\
         source_logo_references={}\n\
         evidence={}\n\
         template_prefixes={}\n\
         black={}\n\
         freeze={}\n\
         coverage={}\n\
         short_info={}\n\
         short_finding={}\n",
        model_hash(options, ocr::OCR_DET_FILENAME)?,
        model_hash(options, ocr::OCR_REC_FILENAME)?,
        model_hash(options, face::FACE_MODEL_FILENAME)?,
        model_hash_if(
            options,
            options.logo_visual_enabled,
            dino::DINO_MODEL_FILENAME
        )?,
        model_hash_if(
            options,
            options.logo_visual_enabled,
            dino::DINO_PROBE_FILENAME
        )?,
        options.per_segment,
        u8::from(options.ocr_enabled),
        u8::from(options.logo_enabled),
        u8::from(options.logo_visual_enabled),
        u8::from(options.face_enabled),
        u8::from(options.source_logo_enabled),
        u8::from(options.source_logo_visual),
        source_logo_catalog_hash(options)?,
        source_logo_references_hash(options)?,
        u8::from(options.evidence_enabled),
        options.template_prefixes.join("\n"),
        thresholds.black_finding_s,
        thresholds.freeze_finding_s,
        thresholds.coverage_warn_s,
        thresholds.short_segment_info_s,
        thresholds.short_segment_finding_s,
    );
    Ok(sha256_text(&canonical))
}

/// Le sidecar de mission explicite prime, sinon on reprend exactement la
/// résolution QA (projet puis dossier vidéo). Son contenu doit invalider le
/// cache : une décision A7 modifiée change les contrôles `mission_overlays`.
fn mission_sidecar_hash(
    video: Option<&Path>,
    project: Option<&Path>,
    options: &QaOptions,
) -> Result<String> {
    let sidecar = match options.mission_sidecar.as_ref() {
        Some(path) => Some(path.clone()),
        None => match video {
            Some(video) => super::find_mission_sidecar(video, project),
            None => project.and_then(super::find_mission_sidecar_for_project),
        },
    };
    let Some(sidecar) = sidecar else {
        return Ok("none".into());
    };
    if !sidecar.is_file() {
        return Ok("missing".into());
    }
    detect::sha256_file(&sidecar)
        .with_context(|| format!("hachage du sidecar de mission de {}", sidecar.display()))
}

fn model_hash(options: &QaOptions, filename: &str) -> Result<String> {
    let Some(directory) = options.models_dir.as_deref() else {
        return Ok("none".into());
    };
    let path = directory.join(filename);
    if !path.is_file() {
        return Ok("missing".into());
    }
    detect::sha256_file(&path).with_context(|| format!("hachage du modèle {}", path.display()))
}

fn model_hash_if(options: &QaOptions, enabled: bool, filename: &str) -> Result<String> {
    if enabled {
        model_hash(options, filename)
    } else {
        Ok("none".into())
    }
}

fn source_logo_catalog_path(options: &QaOptions) -> Option<PathBuf> {
    options.source_logo_catalog.clone().or_else(|| {
        options
            .models_dir
            .as_ref()
            .map(|directory| directory.join(CATALOG_FILENAME))
    })
}

/// Le catalogue spatial change la visibilité du logo : son contenu doit
/// invalider le cache, même quand seul le chemin par défaut est utilisé.
fn source_logo_catalog_hash(options: &QaOptions) -> Result<String> {
    if !options.source_logo_enabled {
        return Ok("none".into());
    }
    let Some(path) = source_logo_catalog_path(options) else {
        return Ok("missing".into());
    };
    if !path.is_file() {
        return Ok("missing".into());
    }
    detect::sha256_file(&path)
        .with_context(|| format!("hachage du catalogue de logos {}", path.display()))
}

/// Les crops de référence sont externes : un changement de contenu doit
/// invalider le cache même si le chemin et le catalogue n'ont pas bougé.
fn source_logo_references_hash(options: &QaOptions) -> Result<String> {
    if !options.source_logo_visual {
        return Ok("none".into());
    }
    let Some(catalog_path) = source_logo_catalog_path(options) else {
        return Ok("missing".into());
    };
    if !catalog_path.is_file() {
        return Ok("missing".into());
    }
    let catalog = SourceLogoCatalog::load(&catalog_path)
        .with_context(|| format!("chargement du catalogue {}", catalog_path.display()))?;
    let Some(root) = catalog.reference_root(options.source_logo_references.as_deref()) else {
        return Ok("missing".into());
    };
    if !root.is_dir() {
        return Ok("missing".into());
    }
    let mut hasher = Sha256::new();
    for emission in &catalog.emissions {
        for variant in &emission.variants {
            // Seul le chemin logique du catalogue est haché : déplacer le
            // dossier de références ne doit pas invalider le cache.
            hasher.update(variant.crop.as_bytes());
            let path = resolve_reference_path(&root, &variant.crop);
            match std::fs::read(&path) {
                Ok(bytes) => {
                    hasher.update((bytes.len() as u64).to_le_bytes());
                    hasher.update(&bytes);
                }
                Err(_) => hasher.update(b"missing"),
            }
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn sha256_text(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn options() -> QaOptions {
        QaOptions::default()
    }

    #[test]
    fn fingerprint_changes_with_export_content() {
        let dir = tempdir().unwrap();
        let video = dir.path().join("export.mp4");
        fs::write(&video, b"first").unwrap();
        let first = fingerprint(&video, None, &options()).unwrap();
        fs::write(&video, b"second").unwrap();
        let second = fingerprint(&video, None, &options()).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn fingerprint_changes_with_project_content() {
        let dir = tempdir().unwrap();
        let video = dir.path().join("export.mp4");
        let project = dir.path().join("export.ecproj");
        fs::write(&video, b"video").unwrap();
        fs::write(&project, b"one").unwrap();
        let first = fingerprint(&video, Some(&project), &options()).unwrap();
        fs::write(&project, b"two").unwrap();
        let second = fingerprint(&video, Some(&project), &options()).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn fingerprint_changes_with_mission_sidecar() {
        let dir = tempdir().unwrap();
        let video = dir.path().join("export.mp4");
        fs::write(&video, b"video").unwrap();
        let projets = dir.path().join("projets");
        let docs = dir.path().join("docs");
        fs::create_dir_all(&projets).unwrap();
        fs::create_dir_all(&docs).unwrap();
        let project = projets.join("clip_9x16.ecproj");
        fs::write(&project, b"project").unwrap();
        let sidecar_path = docs.join("clip_mission.json");
        fs::write(
            &sidecar_path,
            br#"{"project_stem":"clip","mission":{"decision":"noop"}}"#,
        )
        .unwrap();
        let first = fingerprint(&video, Some(&project), &options()).unwrap();
        fs::write(
            &sidecar_path,
            br#"{"project_stem":"clip","mission":{"decision":"apply"}}"#,
        )
        .unwrap();
        let second = fingerprint(&video, Some(&project), &options()).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn fingerprint_changes_with_result_options() {
        let dir = tempdir().unwrap();
        let video = dir.path().join("export.mp4");
        fs::write(&video, b"video").unwrap();
        let base = fingerprint(&video, None, &options()).unwrap();

        let mut changed = options();
        changed.per_segment = 3;
        assert_ne!(base, fingerprint(&video, None, &changed).unwrap());

        let mut changed = options();
        changed.evidence_enabled = false;
        assert_ne!(base, fingerprint(&video, None, &changed).unwrap());

        let mut changed = options();
        changed.face_enabled = false;
        assert_ne!(base, fingerprint(&video, None, &changed).unwrap());

        let mut changed = options();
        changed.logo_enabled = false;
        assert_ne!(base, fingerprint(&video, None, &changed).unwrap());

        let mut changed = options();
        changed.logo_visual_enabled = false;
        assert_ne!(base, fingerprint(&video, None, &changed).unwrap());

        let mut changed = options();
        changed.source_logo_enabled = true;
        assert_ne!(base, fingerprint(&video, None, &changed).unwrap());

        let mut changed = options();
        changed.source_logo_visual = true;
        assert_ne!(base, fingerprint(&video, None, &changed).unwrap());

        let mut changed = options();
        changed.template_prefixes = vec!["SDM - ".to_string()];
        assert_ne!(base, fingerprint(&video, None, &changed).unwrap());
    }

    #[test]
    fn fingerprint_changes_with_explicit_mission_sidecar() {
        let dir = tempdir().unwrap();
        let video = dir.path().join("export.mp4");
        let sidecar = dir.path().join("explicit_mission.json");
        fs::write(&video, b"video").unwrap();
        fs::write(&sidecar, br#"{"mission":{"decision":"noop"}}"#).unwrap();
        let mut options = options();
        options.mission_sidecar = Some(sidecar.clone());
        let first = fingerprint(&video, None, &options).unwrap();
        fs::write(&sidecar, br#"{"mission":{"decision":"apply"}}"#).unwrap();
        let second = fingerprint(&video, None, &options).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn fingerprint_changes_with_video_folder_mission_sidecar() {
        let dir = tempdir().unwrap();
        let video = dir.path().join("export_9x16.mp4");
        let docs = dir.path().join("docs");
        fs::create_dir_all(&docs).unwrap();
        fs::write(&video, b"video").unwrap();
        let sidecar = docs.join("export_mission.json");
        fs::write(
            &sidecar,
            br#"{"project_stem":"export","mission":{"decision":"noop"}}"#,
        )
        .unwrap();
        let first = fingerprint(&video, None, &options()).unwrap();
        fs::write(
            &sidecar,
            br#"{"project_stem":"export","mission":{"decision":"review"}}"#,
        )
        .unwrap();
        let second = fingerprint(&video, None, &options()).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn fingerprint_source_logo_references_ignores_root_path_but_tracks_content() {
        let dir = tempdir().unwrap();
        let video = dir.path().join("export.mp4");
        fs::write(&video, b"video").unwrap();
        let catalog = dir.path().join("source_logos.toml");
        fs::write(
            &catalog,
            r#"
schema = 1
source_resolution = [1920, 1080]

[[emissions]]
name = "66 Minutes"
channel = "M6"
position = "bottom_left"
bbox = [91, 846, 298, 1026]

[[emissions.variants]]
crop = "66_Minutes/crop.png"
bbox = [91, 846, 298, 1026]
"#,
        )
        .unwrap();
        let root_one = dir.path().join("refs-one");
        let root_two = dir.path().join("refs-two");
        for root in [&root_one, &root_two] {
            let crop = root.join("66_Minutes").join("crop.png");
            fs::create_dir_all(crop.parent().unwrap()).unwrap();
            fs::write(&crop, b"png-one").unwrap();
        }
        let mut options = options();
        options.source_logo_visual = true;
        options.source_logo_catalog = Some(catalog.clone());
        options.source_logo_references = Some(root_one.clone());
        let first = fingerprint(&video, None, &options).unwrap();
        options.source_logo_references = Some(root_two.clone());
        let moved = fingerprint(&video, None, &options).unwrap();
        assert_eq!(first, moved);

        let crop = root_two.join("66_Minutes").join("crop.png");
        fs::write(&crop, b"png-two").unwrap();
        let changed = fingerprint(&video, None, &options).unwrap();
        assert_ne!(moved, changed);
    }

    #[test]
    fn fingerprint_is_stable_for_the_same_inputs() {
        let dir = tempdir().unwrap();
        let video = dir.path().join("export.mp4");
        fs::write(&video, b"video").unwrap();
        let first = fingerprint(&video, None, &options()).unwrap();
        let second = fingerprint(&video, None, &options()).unwrap();
        assert_eq!(first, second);
        assert_eq!(first.len(), 64);
    }
}
