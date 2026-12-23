//! A2 — bannière basse pleine largeur, avec abstentions conservatrices.
//!
//! Une bande haute, un logo, une bande partielle, un décor ou une bande dont
//! la géométrie bouge partent en `review`. Seule une bannière basse large,
//! persistante, claire et géométriquement stable est appliquée. Depuis D-056,
//! une bande basse partielle de 35–50 % peut aussi être appliquée si l'OCR
//! confirme un texte persistant et que sa géométrie reste strictement stable ;
//! l'OCR précède alors le gate de largeur. Le gate OCR optionnel (`a2_ocr`)
//! peut confirmer un texte persistant et suppléer une géométrie modérément
//! instable, dans une amplitude bornée ; il ne contourne jamais les
//! garde-fous durs et oppose un veto aux textes changeants. Le prior de logo source documente le candidat sans recadrer ;
//! quand un overlay déclaré cache ce logo, son veto « logo seul » est
//! neutralisé.

use crate::post::detect::{
    band_candidates, band_candidates_with_options, probe_video, BandCandidate, VideoSpecs,
};
use crate::post::ecproj::{CompMeta, Segment};
use crate::post::model::{Action, Decision};
use crate::post::overlay::OverlayMask;
use crate::post::parallel::parallel_map;
use crate::vision::frame::{grab_frame, sample_time, BgrFrame, FrameCache, SAMPLE_COUNT};
use crate::vision::logo_detector::ExecutionDevice;
use crate::vision::ocr::{DetEngine, OcrSessionConfig, RecEngine};
use crate::vision::source_logo::{bbox_area, bbox_intersection_area, clip_bbox, SourceLogoPrior};
use crate::vision::text::normalize_text;
use anyhow::{Context, Result};
use serde_json::{json, Map, Value};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Instant;
use workflow_core::HardwareLock;
use workflow_schema::round::round_to;

const BANNER_MIN_WIDTH: f64 = 0.50;
/// Seuil abaissé pour les bandes basses partielles confirmées par OCR (R3).
/// Il coïncide avec `LOGO_MAX_WIDTH` : en dessous, le candidat reste un logo.
const BANNER_MIN_WIDTH_OCR: f64 = 0.35;
const BANNER_MIN_PERSISTENCE: f64 = 0.60;
const LOGO_MAX_WIDTH: f64 = 0.35;
const BANNER_MAX_HEIGHT: i64 = 200;
const BANNER_MIN_HEIGHT: i64 = 24;
const DARK_MEDIAN: f64 = 60.0;
const ANIM_STD: f64 = 35.0;
const GEOM_STD: f64 = 12.0;

/// Échantillonnage du gate OCR A2 : même cadence que le contrôle logos QA.
const A2_OCR_SAMPLES: usize = SAMPLE_COUNT;
const A2_OCR_MARGIN_PX: i64 = 16;
const A2_OCR_MIN_CROP_HEIGHT: i64 = 30;
/// Part minimale d'une détection contenue dans la bbox logo pour la retirer
/// du groupe dominant.
const A2_OCR_LOGO_OVERLAP: f64 = 0.60;
/// Part minimale du logo projeté couverte par un overlay déclaré pour le
/// considérer comme caché dans la composition. Plus stricte que le masque QA :
/// un logo à moitié visible peut encore porter du texte.
const A2_LOGO_OVERLAY_HIDDEN: f64 = 0.90;
const A2_OCR_MIN_FRAMES: usize = 6;
const A2_OCR_MIN_SCORE: f64 = 0.55;
const A2_OCR_MIN_TEXT_LEN: usize = 2;
const A2_OCR_TEXT_PERSISTENCE: f64 = 0.60;
const A2_OCR_DOMINANT_RATIO: f64 = 0.80;
const A2_OCR_CHANGING_RATIO: f64 = 0.60;
const A2_OCR_Y_DRIFT_1080: f64 = 12.0;
const A2_OCR_SCORE: f64 = 0.80;
const A2_OCR_OVERLAP: f64 = 0.50;
const A2_OCR_COVERAGE_X: f64 = 0.25;
/// Nombre de threads intra-op par défaut si `a2_ocr_threads` n'est pas fourni.
pub const A2_OCR_DEFAULT_THREADS: usize = 2;
/// L'override OCR de la géométrie reste borné : au-delà de deux fois
/// `GEOM_STD`, la hauteur du candidat n'est plus fiable pour la formule de
/// scale, même si le texte est stable.
const OCR_GEOM_OVERRIDE_FACTOR: f64 = 2.0;

/// Modèles et runtime du gate OCR A2. Les chemins sont résolus par
/// `PostOptions` depuis `paths.models` quand ils sont relatifs.
#[derive(Debug, Clone)]
pub struct A2OcrOptions {
    pub det_model: PathBuf,
    pub rec_model: PathBuf,
    pub onnxruntime: Option<PathBuf>,
    /// Threads intra-op par session det/rec. Les deux sessions tournent
    /// séquentiellement, pas en parallèle.
    pub intra_threads: usize,
    /// `cpu` (défaut) ou `cuda` pour les sessions ONNX PP-OCR.
    pub device: ExecutionDevice,
    /// Répertoires CUDA/cuDNN supplémentaires pour le runtime OCR.
    pub cuda_lib_dirs: Vec<PathBuf>,
    /// Découvre les répertoires `nvidia/*/lib` voisins de `onnxruntime`.
    pub auto_cuda_libs: bool,
    /// Verrou matériel partagé (obligatoire quand le provider CUDA est actif).
    pub hardware_lock: PathBuf,
    /// Travailleurs parallèles pour l'extraction des 12 frames OCR.
    pub frame_workers: usize,
}

/// Sessions OCR A2 réutilisées sur tout un lot de post-traitement.
///
/// Le chargement des modèles PP-OCR est coûteux ; une seule paire det/rec
/// reste ouverte pour les projets successifs. En CUDA, le verrou matériel
/// est conservé avec les sessions et relâché après leur destruction, ou
/// immédiatement en cas de repli CPU effectif.
pub(crate) struct A2OcrRuntime {
    options: A2OcrOptions,
    det: Option<DetEngine>,
    rec: Option<RecEngine>,
    lock: Option<HardwareLock>,
}

impl A2OcrRuntime {
    pub(crate) fn new(options: A2OcrOptions) -> Self {
        Self {
            options,
            det: None,
            rec: None,
            lock: None,
        }
    }

    fn load_engines(&self, device: ExecutionDevice) -> Result<(DetEngine, RecEngine)> {
        let config = OcrSessionConfig {
            onnxruntime: self.options.onnxruntime.as_deref(),
            device,
            intra_threads: Some(self.options.intra_threads.max(1)),
            cuda_lib_dirs: &self.options.cuda_lib_dirs,
            auto_cuda_libs: self.options.auto_cuda_libs,
        };
        let det = DetEngine::load_with(&self.options.det_model, &config)?;
        let rec = RecEngine::load_with(&self.options.rec_model, &config)?;
        Ok((det, rec))
    }

    fn engines(&mut self) -> Result<(&mut DetEngine, &mut RecEngine)> {
        if self.det.is_none() || self.rec.is_none() {
            self.det = None;
            self.rec = None;
            // Un verrou résiduel ne doit jamais survivre à un chargement
            // partiel : on le libère avant toute nouvelle tentative.
            self.lock = None;
            let mut cuda_loaded = false;
            if self.options.device == ExecutionDevice::Cuda {
                match HardwareLock::acquire(&self.options.hardware_lock, false) {
                    Ok(lock) => match self.load_engines(ExecutionDevice::Cuda) {
                        Ok((det, rec)) => {
                            self.det = Some(det);
                            self.rec = Some(rec);
                            // Le verrou n'est conservé qu'une fois les deux
                            // moteurs CUDA chargés.
                            self.lock = Some(lock);
                            cuda_loaded = true;
                        }
                        Err(error) => {
                            drop(lock);
                            tracing::warn!(
                                error = %error,
                                "OCR A2: provider CUDA indisponible, repli des sessions sur le CPU"
                            );
                        }
                    },
                    Err(error) => {
                        tracing::warn!(
                            error = %error,
                            "OCR A2: verrou matériel indisponible, repli de la session sur le CPU"
                        );
                    }
                }
            }
            if !cuda_loaded {
                let (det, rec) = self.load_engines(ExecutionDevice::Cpu)?;
                self.det = Some(det);
                self.rec = Some(rec);
                self.lock = None;
            }
        }
        match (self.det.as_mut(), self.rec.as_mut()) {
            (Some(det), Some(rec)) => Ok((det, rec)),
            _ => anyhow::bail!("moteurs OCR A2 non chargés"),
        }
    }
}

/// Politique A2 attachée à une émission (shadow Corpus 4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct A2EmissionPrior {
    /// Toute promotion A2 de l'émission repasse en revue.
    pub review_only: bool,
    /// Une revue de bandeau confirmée par OCR, à ±8 pts de 200 %, devient apply.
    pub review_banner_apply: bool,
}

/// Politique A2 : marge de scale et gate OCR optionnel.
#[derive(Debug, Clone)]
pub struct A2Options {
    pub margin: f64,
    /// Threads du décodeur ffmpeg pour le scan des bandes (0 = défaut).
    pub band_threads: usize,
    pub ocr: Option<A2OcrOptions>,
    /// Triage conservateur des revues validé par le shadow Corpus 4.
    pub triage: bool,
    /// Prior de l'émission courante, résolu par le registre de logos source.
    pub emission_prior: Option<A2EmissionPrior>,
    /// Nom d'émission, conservé dans les détails pour l'audit.
    pub emission_name: Option<String>,
    /// Prior spatial du logo de programme, déjà remis à l'échelle source.
    /// Il documente le candidat, retire le texte du logo du groupe OCR
    /// dominant et peut déclencher un `review` « logo seul » ; il ne recadre
    /// jamais.
    pub logo_prior: Option<SourceLogoPrior>,
    /// Masque des overlays déclarés dans le `.ecproj`. Un logo caché par un
    /// habillage ne doit pas déclencher le veto « logo seul ».
    pub overlay: Option<OverlayMask>,
}

#[derive(Debug, Clone)]
struct A2OcrEvidence {
    samples: usize,
    samples_with_text: usize,
    detections_total: usize,
    frame_errors: usize,
    dominant_text: String,
    dominant_bbox: [i64; 4],
    texts: Vec<A2OcrText>,
    /// Textes lus dans la bbox du logo source, exclus du groupe dominant.
    logo_texts: Vec<A2OcrText>,
    logo_detections_total: usize,
    /// Vrai si la seule preuve textuelle est le logo source.
    logo_only: bool,
    /// Échantillons (sur 12) où le logo projeté est visible dans le cadre.
    logo_visible_samples: usize,
    /// Échantillons où le logo visible est presque entièrement couvert par un
    /// overlay déclaré.
    logo_overlay_samples: usize,
    logo_hidden_by_overlay: bool,
    /// Faux quand aucun prior n'est fourni : les clés logo restent absentes
    /// du JSON pour ne pas modifier la sortie OCR existante.
    logo_tracking: bool,
    text_persistence: f64,
    dominant_ratio: f64,
    y_drift_px: f64,
    score: f64,
    overlap: f64,
    coverage_x: f64,
    timing_ms: u64,
}

#[derive(Debug, Clone)]
struct A2OcrText {
    text: String,
    samples: usize,
    coverage_x: f64,
}

impl A2OcrEvidence {
    fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("samples".into(), json!(self.samples));
        object.insert("samples_with_text".into(), json!(self.samples_with_text));
        object.insert("detections_total".into(), json!(self.detections_total));
        object.insert("frame_errors".into(), json!(self.frame_errors));
        object.insert("text".into(), json!(self.dominant_text));
        object.insert("bbox".into(), json!(self.dominant_bbox));
        object.insert("text_persistence".into(), json!(self.text_persistence));
        object.insert("dominant_ratio".into(), json!(self.dominant_ratio));
        object.insert("y_drift_px".into(), json!(self.y_drift_px));
        object.insert("score".into(), json!(self.score));
        object.insert("overlap".into(), json!(self.overlap));
        object.insert("coverage_x".into(), json!(self.coverage_x));
        object.insert(
            "texts".into(),
            Value::Array(
                self.texts
                    .iter()
                    .map(|text| {
                        json!({
                            "text": text.text,
                            "samples": text.samples,
                            "coverage_x": text.coverage_x,
                        })
                    })
                    .collect(),
            ),
        );
        if self.logo_tracking {
            object.insert(
                "logo_texts".into(),
                Value::Array(
                    self.logo_texts
                        .iter()
                        .map(|text| {
                            json!({
                                "text": text.text,
                                "samples": text.samples,
                                "coverage_x": text.coverage_x,
                            })
                        })
                        .collect(),
                ),
            );
            object.insert(
                "logo_detections_total".into(),
                json!(self.logo_detections_total),
            );
            object.insert("logo_only".into(), json!(self.logo_only));
            object.insert(
                "logo_visible_samples".into(),
                json!(self.logo_visible_samples),
            );
            object.insert(
                "logo_overlay_samples".into(),
                json!(self.logo_overlay_samples),
            );
            object.insert(
                "logo_hidden_by_overlay".into(),
                json!(self.logo_hidden_by_overlay),
            );
        }
        object.insert("timing_ms".into(), json!(self.timing_ms));
        Value::Object(object)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OcrVerdict {
    /// Texte persistant, dominant et stable : bandeau fixe confirmé.
    Confirmed,
    /// Texte présent mais dominant trop faible : sous-titres probables.
    Changing,
    /// Preuve insuffisante : la décision A2 actuelle reste, avec revue si
    /// elle aurait appliqué.
    Ambiguous,
    /// Texte absent ou trop rare : décision A2 actuelle, sans dégradation.
    Sparse,
    /// Le seul texte lu appartient au logo source : jamais une bannière.
    LogoOnly,
}

/// Frames OCR extraites avant le lancement d'A1 pour ne pas faire concourir
/// douze ffmpeg de seek avec les cropdetect A1.
pub(crate) struct PrecomputedOcrFrames {
    frames: Vec<Option<BgrFrame>>,
}

/// Prédit si `decide_impl` appellera le gate OCR (même candidat, mêmes
/// garde-fous durs) sans lancer l'inférence. Utilisé pour n'extraire les
/// frames que sur les projets qui en ont réellement besoin.
pub(crate) fn ocr_gate_needed(
    segments: &[Segment],
    candidates: &[BandCandidate],
    source_height: u32,
    comp_height: f64,
    margin: f64,
) -> bool {
    struct ProbeGate<'a>(&'a Cell<bool>);
    impl OcrEvidenceSource for ProbeGate<'_> {
        fn evidence(&self, _candidate: &BandCandidate) -> Option<A2OcrEvidence> {
            self.0.set(true);
            None
        }
    }
    let called = Cell::new(false);
    let gate = ProbeGate(&called);
    let _ = decide_impl(
        segments,
        candidates,
        source_height,
        comp_height,
        margin,
        Some(&gate),
    );
    called.get()
}

/// Extrait les 12 frames OCR en parallèle avant A1. Les erreurs sont
/// journalisées ici puis comptées comme `frame_errors` par le gate, comme
/// dans l'extraction historique.
pub(crate) fn preload_ocr_frames(
    ffmpeg: &Path,
    video: &Path,
    specs: &VideoSpecs,
    workers: usize,
) -> PrecomputedOcrFrames {
    let width = specs.width as usize;
    let height = specs.height as usize;
    let mut frames = Vec::with_capacity(A2_OCR_SAMPLES);
    if workers <= 1 {
        for index in 0..A2_OCR_SAMPLES {
            let time = sample_time(specs.duration_s, index);
            match grab_frame(ffmpeg, video, time, width, height) {
                Ok(frame) => frames.push(frame),
                Err(error) => {
                    tracing::warn!(time, error = %error, "extraction de frame A2 OCR en échec");
                    frames.push(None);
                }
            }
        }
    } else {
        let indices: Vec<usize> = (0..A2_OCR_SAMPLES).collect();
        let extracted = parallel_map(&indices, workers, |_, index| {
            let time = sample_time(specs.duration_s, *index);
            let result = grab_frame(ffmpeg, video, time, width, height);
            (*index, time, result)
        });
        for (_index, time, result) in extracted {
            match result {
                Ok(frame) => frames.push(frame),
                Err(error) => {
                    tracing::warn!(time, error = %error, "extraction de frame A2 OCR en échec");
                    frames.push(None);
                }
            }
        }
    }
    PrecomputedOcrFrames { frames }
}

struct OcrGate<'a> {
    video: &'a Path,
    ffmpeg: &'a Path,
    specs: &'a VideoSpecs,
    options: &'a A2OcrOptions,
    logo_prior: Option<&'a SourceLogoPrior>,
    logo_coverage: LogoOverlayCoverage,
    frames: Option<&'a FrameCache>,
    preloaded_frames: Option<&'a PrecomputedOcrFrames>,
    runtime: &'a Mutex<A2OcrRuntime>,
}

trait OcrEvidenceSource {
    fn evidence(&self, candidate: &BandCandidate) -> Option<A2OcrEvidence>;
}

impl OcrEvidenceSource for OcrGate<'_> {
    fn evidence(&self, candidate: &BandCandidate) -> Option<A2OcrEvidence> {
        match collect_ocr_evidence(
            self.video,
            self.ffmpeg,
            self.specs,
            candidate,
            self.options,
            self.logo_prior,
            self.logo_coverage,
            self.frames,
            self.preloaded_frames,
            self.runtime,
        ) {
            Ok(evidence) => Some(evidence),
            Err(error) => {
                tracing::warn!("A2 OCR ignoré pour {}: {error:#}", self.video.display());
                None
            }
        }
    }
}

/// Prépare le scan des bandes avant de lancer A1, pour que A1 recouvre
/// l'OCR A2 plutôt que le décodage ffmpeg du scan des bandes. Retourne
/// `None` si les specs manquent : `decide_a2` fera alors le probe lui-même.
pub(crate) fn prepare_band_candidates(
    ffmpeg: &Path,
    video: Option<&Path>,
    specs: Option<&VideoSpecs>,
    band_threads: usize,
) -> Option<Result<Vec<BandCandidate>, String>> {
    let (video, specs) = (video?, specs?);
    Some(
        band_candidates_with_options(ffmpeg, video, specs, band_threads)
            .map_err(|error| format!("{error}")),
    )
}

/// Ajoute un code de raison stable dans `details` sans modifier le texte
/// français destiné aux humains. Le triage et les priors d'émission ne
/// doivent jamais dépendre du libellé.
fn tagged_decision(mut decision: Decision, reason_code: &str) -> Decision {
    if let Value::Object(object) = &mut decision.details {
        object.insert("reason_code".into(), json!(reason_code));
    }
    decision
}

/// Garde-fous de géométrie globale évalués avant tout scan coûteux des
/// bandes : un segment keyframé ou des échelles hétérogènes interdisent un
/// recadrage A2 global.
pub(crate) fn segment_geometry_blocked(segments: &[Segment]) -> bool {
    if segments.iter().any(|segment| segment.keyframed()) {
        return true;
    }
    let mut scales: Vec<f64> = segments.iter().map(|segment| segment.scale).collect();
    scales.sort_by(f64::total_cmp);
    scales.dedup_by(|left, right| left.total_cmp(right) == std::cmp::Ordering::Equal);
    scales.len() > 1
}

fn segment_guard_decision(segments: &[Segment]) -> Option<Decision> {
    let keyframed: Vec<&Segment> = segments
        .iter()
        .filter(|segment| segment.keyframed())
        .collect();
    if !keyframed.is_empty() {
        return Some(tagged_decision(
            Decision::review(
                "A2",
                "comp",
                format!(
                    "{} segment(s) keyframé(s), A2 ne modifie pas les clés de Position",
                    keyframed.len()
                ),
                0.4,
                json!({
                    "keyframed_segments": keyframed
                        .iter()
                        .map(|segment| segment.name.clone())
                        .collect::<Vec<_>>()
                }),
            ),
            "keyframed_segments",
        ));
    }
    let mut scales: Vec<f64> = segments.iter().map(|segment| segment.scale).collect();
    scales.sort_by(f64::total_cmp);
    scales.dedup_by(|left, right| left.total_cmp(right) == std::cmp::Ordering::Equal);
    if scales.len() > 1 {
        return Some(tagged_decision(
            Decision::review(
                "A2",
                "comp",
                format!("échelles hétérogènes ({scales:?}), A2 n'applique pas un scale global"),
                0.4,
                json!({"scales": scales}),
            ),
            "heterogeneous_scales",
        ));
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn decide_a2(
    segments: &[Segment],
    video: Option<&Path>,
    ffmpeg: &Path,
    ffprobe: &Path,
    meta: &CompMeta,
    source_height: u32,
    options: &A2Options,
    frames: Option<&FrameCache>,
    specs: Option<&VideoSpecs>,
    prepared_bands: Option<Result<Vec<BandCandidate>, String>>,
    precomputed_frames: Option<PrecomputedOcrFrames>,
    runtime: &Mutex<A2OcrRuntime>,
) -> Vec<Decision> {
    let margin = options.margin;
    let ocr = options.ocr.as_ref();
    let Some(video) = video else {
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                "vidéo source introuvable, A2 non calculé",
                0.2,
                json!({"reason": "video_missing"}),
            ),
            "video_missing",
        )];
    };
    if meta.width != 1080 || meta.height != 1920 {
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                format!(
                    "composition {}x{}, A2 exige 1080x1920",
                    meta.width, meta.height
                ),
                0.2,
                json!({"width": meta.width, "height": meta.height}),
            ),
            "composition_size_unsupported",
        )];
    }
    if let Some(decision) = segment_guard_decision(segments) {
        return vec![decision];
    }
    let owned_specs = if specs.is_none() {
        probe_video(ffprobe, video).ok()
    } else {
        None
    };
    let resolved_specs = specs.or(owned_specs.as_ref());
    let candidates = match prepared_bands {
        Some(Ok(candidates)) => Ok(candidates),
        Some(Err(error)) => Err(anyhow::anyhow!("{error}")),
        None => match resolved_specs {
            Some(specs) => band_candidates_with_options(ffmpeg, video, specs, options.band_threads),
            None => band_candidates(ffmpeg, ffprobe, video),
        },
    };
    let candidates = match candidates {
        Ok(candidates) => candidates,
        Err(error) => {
            return vec![tagged_decision(
                Decision::review(
                    "A2",
                    "comp",
                    format!("détection des bandes en échec: {error}"),
                    0.2,
                    json!({"reason": "band_detection_failed"}),
                ),
                "band_detection_failed",
            )];
        }
    };
    let ocr_specs = match ocr {
        Some(options) if !options.det_model.is_file() || !options.rec_model.is_file() => {
            tracing::warn!(
                "A2 OCR activé mais modèles absents ({} / {}), décision A2 actuelle",
                options.det_model.display(),
                options.rec_model.display()
            );
            None
        }
        Some(_) => resolved_specs.cloned(),
        None => None,
    };
    let gate = match (ocr, ocr_specs.as_ref()) {
        (Some(ocr_options), Some(specs)) => Some(OcrGate {
            video,
            ffmpeg,
            specs,
            options: ocr_options,
            logo_prior: options.logo_prior.as_ref(),
            logo_coverage: match options.logo_prior.as_ref() {
                Some(prior) => logo_overlay_coverage(
                    prior,
                    segments,
                    meta,
                    options.overlay.as_ref(),
                    specs.duration_s,
                ),
                None => LogoOverlayCoverage::default(),
            },
            frames,
            preloaded_frames: precomputed_frames.as_ref(),
            runtime,
        }),
        _ => None,
    };
    let mut decisions = decide_impl(
        segments,
        &candidates,
        source_height,
        meta.height as f64,
        margin,
        gate.as_ref().map(|gate| gate as &dyn OcrEvidenceSource),
    );
    if let Some(prior) = options.emission_prior {
        // Les politiques explicites de l'exploitant priment sur les
        // heuristiques générales : le prior s'applique avant le triage, qui
        // ne doit ni promouvoir ni nooper une décision `review_only`.
        apply_emission_prior(&mut decisions, prior, options.emission_name.as_deref());
    }
    if options.triage {
        triage_reviews(&mut decisions, source_height, meta.height as f64, margin);
    }
    if let Some(prior) = options.logo_prior.as_ref() {
        annotate_source_logo(
            &mut decisions,
            prior,
            segments,
            meta,
            options.overlay.as_ref(),
        );
    }
    decisions
}

/// Triage conservateur des revues A2 (shadow Corpus 4).
///
/// - `décor bas` sans OCR et cible hors 190–300 % -> noop ;
/// - `logo étroit` avec OCR `logo_only` -> noop ;
/// - `bande sombre` confirmée par OCR, géométrie stable et cible ≤ 300 % ->
///   apply.
///
/// Tout le reste conserve la décision d'origine. Le triage ne touche jamais
/// un apply existant.
fn triage_reviews(decisions: &mut [Decision], source_height: u32, comp_height: f64, margin: f64) {
    let scale_ratio = source_height as f64 / 1080.0;
    let geom_std = 12.0 * scale_ratio;
    for decision in decisions {
        if decision.code != "A2" || decision.action != Action::Review {
            continue;
        }
        // Une politique `review_only` est un veto explicite : le triage ne
        // doit ni promouvoir la revue en apply ni la transformer en noop.
        if decision
            .details
            .get("emission_prior_rule")
            .and_then(Value::as_str)
            == Some("review_only")
        {
            continue;
        }
        let reason_code = decision
            .details
            .get("reason_code")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let has_ocr = decision.details.get("ocr").is_some();
        if reason_code == "band_too_tall" && !has_ocr {
            let height = decision
                .details
                .get("height")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let active = source_height as f64 - height;
            if height > 200.0 * scale_ratio && active > 0.0 {
                let scale = round_to(comp_height / active * 100.0 * margin, 1);
                if !(190.0..=300.0).contains(&scale) {
                    if let Value::Object(object) = &mut decision.details {
                        object.insert("scale_target".into(), json!(scale));
                        object.insert("triage".into(), json!("decor_bas_hors_bande"));
                    }
                    decision.action = Action::Noop;
                    decision.reason = format!(
                        "zone basse haute ({height:.0} px), cible {scale}% hors bandeau 190–300 % : \
                         aucun recadrage"
                    );
                    decision.confidence = 0.6;
                    continue;
                }
            }
        }
        if reason_code == "narrow_logo_only" {
            if let Value::Object(object) = &mut decision.details {
                object.insert("triage".into(), json!("logo_etroit_logo_only"));
            }
            decision.action = Action::Noop;
            decision.reason =
                "zone basse étroite, texte du logo source uniquement : aucun recadrage".into();
            decision.confidence = 0.6;
            continue;
        }
        if reason_code == "dark_banner_ocr_confirmed" {
            // Le motif textuel ne suffit pas : on revérifie la preuve OCR
            // structurée avant de promouvoir une revue en apply.
            let Some(ocr) = decision.details.get("ocr") else {
                continue;
            };
            let ocr_confirmed = ocr
                .get("text_persistence")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                >= 0.60
                && ocr
                    .get("dominant_ratio")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
                    >= 0.80
                && ocr.get("score").and_then(Value::as_f64).unwrap_or(0.0) >= 0.55;
            let scale = decision
                .details
                .get("scale_target")
                .and_then(Value::as_f64)
                .unwrap_or(f64::INFINITY);
            let center_std = decision
                .details
                .get("center_y_std")
                .and_then(Value::as_f64)
                .unwrap_or(f64::INFINITY);
            let height_std = decision
                .details
                .get("height_std")
                .and_then(Value::as_f64)
                .unwrap_or(f64::INFINITY);
            if ocr_confirmed && scale <= 300.0 && center_std <= geom_std && height_std <= geom_std {
                let height = decision
                    .details
                    .get("height")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                if let Value::Object(object) = &mut decision.details {
                    object.insert("triage".into(), json!("bande_sombre_ocr_confirme"));
                }
                decision.action = Action::Apply;
                decision.reason = format!(
                    "bande basse sombre ({height:.0} px), texte persistant confirmé par OCR \
                     -> {scale}%"
                );
                decision.confidence = 0.85;
            }
        }
    }
}

/// Applique le prior d'émission sans jamais contourner un veto géométrique.
fn apply_emission_prior(decisions: &mut [Decision], prior: A2EmissionPrior, name: Option<&str>) {
    let Some(name) = name else {
        return;
    };
    for decision in decisions {
        if decision.code != "A2" {
            continue;
        }
        if prior.review_only {
            // Le marqueur est posé sur toute décision A2 non-noop, y compris
            // les revues : c'est lui qui empêche le triage de promouvoir une
            // revue en apply après le prior.
            if decision.action == Action::Noop {
                continue;
            }
            if let Value::Object(object) = &mut decision.details {
                object.insert("emission_prior".into(), json!(name));
                object.insert("emission_prior_rule".into(), json!("review_only"));
            }
            if decision.action == Action::Apply {
                decision.action = Action::Review;
                decision.reason = format!("prior d'émission {name} : revue systématique");
                decision.confidence = 0.4;
            }
            continue;
        }
        // `review_only` est prioritaire : une émission ne peut pas à la fois
        // exiger une revue systématique et promouvoir ses bandeaux.
        if prior.review_banner_apply && !prior.review_only && decision.action == Action::Review {
            let Some(ocr) = decision.details.get("ocr") else {
                continue;
            };
            let confirmed = ocr
                .get("text_persistence")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                >= 0.60
                && ocr
                    .get("dominant_ratio")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
                    >= 0.80
                && ocr.get("score").and_then(Value::as_f64).unwrap_or(0.0) >= 0.55;
            let scale = decision
                .details
                .get("scale_target")
                .and_then(Value::as_f64)
                .unwrap_or(f64::INFINITY);
            let reason_code = decision
                .details
                .get("reason_code")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let banner = matches!(
                reason_code,
                "dark_banner_ocr_confirmed" | "banner_ocr_confirmed"
            );
            if confirmed && banner && (192.0..=208.0).contains(&scale) {
                if let Value::Object(object) = &mut decision.details {
                    object.insert("emission_prior".into(), json!(name));
                    object.insert("emission_prior_rule".into(), json!("review_banner_apply"));
                }
                decision.action = Action::Apply;
                decision.reason = format!(
                    "bandeau confirmé par OCR, cible {scale}% à ±8 pts de 200 % \
                     (prior {name})"
                );
                decision.confidence = 0.85;
            }
        }
    }
}

pub fn decide_from_candidates(
    segments: &[Segment],
    candidates: &[BandCandidate],
    source_height: u32,
    comp_height: f64,
    margin: f64,
) -> Vec<Decision> {
    decide_impl(
        segments,
        candidates,
        source_height,
        comp_height,
        margin,
        None,
    )
}

/// Annote les décisions A2 avec le prior spatial du logo, sans changer leur
/// action. La visibilité dans la composition est calculée avec les
/// transformations du projet (keyframes de Position comprises).
fn annotate_source_logo(
    decisions: &mut [Decision],
    prior: &SourceLogoPrior,
    segments: &[Segment],
    meta: &CompMeta,
    overlay: Option<&OverlayMask>,
) {
    for decision in decisions {
        if decision.code != "A2" {
            continue;
        }
        let Some(candidate) = bbox_from_details(&decision.details) else {
            continue;
        };
        if let Some(details) = source_logo_details(prior, candidate, segments, meta, overlay) {
            if let Value::Object(object) = &mut decision.details {
                object.insert("source_logo".into(), details);
            }
        }
    }
}

fn bbox_from_details(details: &Value) -> Option<[f64; 4]> {
    let values = details.get("bbox")?.as_array()?;
    if values.len() != 4 {
        return None;
    }
    Some([
        values[0].as_f64()?,
        values[1].as_f64()?,
        values[2].as_f64()?,
        values[3].as_f64()?,
    ])
}

fn source_logo_details(
    prior: &SourceLogoPrior,
    candidate: [f64; 4],
    segments: &[Segment],
    meta: &CompMeta,
    overlay: Option<&OverlayMask>,
) -> Option<Value> {
    let overlap = bbox_intersection_area(prior.bbox, candidate);
    if overlap <= 0.0 {
        return None;
    }
    let overlay = overlay.filter(|mask| !mask.is_empty());
    let logo_area = bbox_area(prior.bbox).max(1.0);
    let candidate_area = bbox_area(candidate).max(1.0);
    let mut best_ratio = 0.0f64;
    let mut best_uncovered = 0.0f64;
    let mut best_bbox = None;
    let mut best_coverage = 0.0f64;
    let mut projected_any = false;
    for segment in segments {
        let middle = segment.start + segment.duration() / 2.0;
        for time in [segment.start, middle, segment.end] {
            let Some(projected) = segment.project_bbox(prior.bbox, time) else {
                continue;
            };
            projected_any = true;
            let Some(clipped) = clip_bbox(projected, meta.width, meta.height) else {
                continue;
            };
            let projected_area = bbox_area(projected).max(1.0);
            let ratio = bbox_area(clipped) / projected_area;
            let covered = overlay
                .map(|mask| {
                    mask.coverage_ratio(xyxy_to_xywh(clipped), time, meta.width, meta.height)
                })
                .unwrap_or(0.0);
            best_uncovered = best_uncovered.max(ratio * (1.0 - covered));
            if ratio > best_ratio {
                best_ratio = ratio;
                best_bbox = Some(clipped);
                best_coverage = covered;
            }
        }
    }
    let mut object = Map::new();
    object.insert("name".into(), json!(prior.name));
    object.insert("channel".into(), json!(prior.channel));
    object.insert("position".into(), json!(prior.position));
    object.insert(
        "bbox".into(),
        json!([
            round_to(prior.bbox[0], 1),
            round_to(prior.bbox[1], 1),
            round_to(prior.bbox[2], 1),
            round_to(prior.bbox[3], 1)
        ]),
    );
    object.insert(
        "logo_in_candidate".into(),
        json!(round_to((overlap / logo_area).min(1.0), 3)),
    );
    object.insert(
        "candidate_covered".into(),
        json!(round_to((overlap / candidate_area).min(1.0), 3)),
    );
    if projected_any {
        object.insert("visible_in_comp".into(), json!(best_uncovered >= 0.10));
        object.insert(
            "visible_ratio".into(),
            json!(round_to(best_ratio.min(1.0), 3)),
        );
        if overlay.is_some() && best_coverage > 0.0 {
            object.insert(
                "overlay_covered".into(),
                json!(round_to(best_coverage.min(1.0), 3)),
            );
            if best_ratio >= 0.10 && best_uncovered < 0.10 {
                object.insert("hidden_by_overlay".into(), json!(true));
            }
        }
    } else {
        object.insert("projection".into(), json!("unsupported"));
    }
    if let Some(bbox) = best_bbox {
        object.insert(
            "projected_bbox".into(),
            json!([
                round_to(bbox[0], 1),
                round_to(bbox[1], 1),
                round_to(bbox[2], 1),
                round_to(bbox[3], 1)
            ]),
        );
    }
    Some(Value::Object(object))
}

/// Couverture du logo projeté par les overlays déclarés, aux instants du gate
/// OCR. Un logo n'est « caché » que si toutes ses occurrences visibles sont
/// presque entièrement couvertes.
#[derive(Debug, Clone, Copy, Default)]
struct LogoOverlayCoverage {
    visible: usize,
    hidden: usize,
}

impl LogoOverlayCoverage {
    fn is_hidden(self) -> bool {
        self.visible > 0 && self.hidden == self.visible
    }
}

fn logo_overlay_coverage(
    prior: &SourceLogoPrior,
    segments: &[Segment],
    meta: &CompMeta,
    overlay: Option<&OverlayMask>,
    duration: f64,
) -> LogoOverlayCoverage {
    let mut coverage = LogoOverlayCoverage::default();
    if duration <= 0.0 {
        return coverage;
    }
    for index in 0..A2_OCR_SAMPLES {
        let time = sample_time(duration, index);
        let Some(segment) = segments
            .iter()
            .find(|segment| time >= segment.start && time <= segment.end)
        else {
            continue;
        };
        let Some(projected) = segment.project_bbox(prior.bbox, time) else {
            continue;
        };
        let Some(clipped) = clip_bbox(projected, meta.width, meta.height) else {
            continue;
        };
        let ratio = bbox_area(clipped) / bbox_area(projected).max(1.0);
        if ratio < 0.10 {
            continue;
        }
        coverage.visible += 1;
        let covered = overlay
            .map(|mask| mask.coverage_ratio(xyxy_to_xywh(clipped), time, meta.width, meta.height))
            .unwrap_or(0.0);
        if covered >= A2_LOGO_OVERLAY_HIDDEN {
            coverage.hidden += 1;
        }
    }
    coverage
}

/// `OverlayMask::overlap_ratio`/`coverage_ratio` attendent
/// `[x, y, largeur, hauteur]` ; les projections du projet sont en
/// `[x0, y0, x1, y1]`.
fn xyxy_to_xywh(bbox: [f64; 4]) -> [f64; 4] {
    [
        bbox[0],
        bbox[1],
        (bbox[2] - bbox[0]).max(0.0),
        (bbox[3] - bbox[1]).max(0.0),
    ]
}

fn decide_impl(
    segments: &[Segment],
    candidates: &[BandCandidate],
    source_height: u32,
    comp_height: f64,
    margin: f64,
    ocr: Option<&dyn OcrEvidenceSource>,
) -> Vec<Decision> {
    if candidates.is_empty() {
        return vec![tagged_decision(
            Decision::noop("A2", "comp", "aucune bande persistante", 0.7, json!({})),
            "no_persistent_band",
        )];
    }
    let scale_ratio = source_height as f64 / 1080.0;
    let min_height = round_to(BANNER_MIN_HEIGHT as f64 * scale_ratio, 0) as i64;
    let max_height = round_to(BANNER_MAX_HEIGHT as f64 * scale_ratio, 0) as i64;
    let geom_std = GEOM_STD * scale_ratio;
    if let Some(decision) = segment_guard_decision(segments) {
        return vec![decision];
    }

    let top: Vec<&BandCandidate> = candidates
        .iter()
        .filter(|candidate| candidate.zone == "top" && plausible(candidate, min_height, max_height))
        .collect();
    if !top.is_empty() {
        let all: Vec<Value> = top.iter().map(|candidate| base(candidate)).collect();
        return top
            .iter()
            .map(|candidate| {
                let mut details = base(candidate);
                details["candidates"] = Value::Array(all.clone());
                tagged_decision(
                    Decision::review(
                        "A2",
                        "comp",
                        format!(
                            "bande haute {} px, largeur {:.0}%, position à valider",
                            candidate.height_src,
                            candidate.width_frac * 100.0
                        ),
                        0.45,
                        details,
                    ),
                    "top_band",
                )
            })
            .collect();
    }

    let bottom: Vec<&BandCandidate> = candidates
        .iter()
        .filter(|candidate| candidate.zone == "bottom")
        .collect();
    if bottom.is_empty() {
        return vec![tagged_decision(
            Decision::noop(
                "A2",
                "comp",
                "aucune bande basse persistante",
                0.7,
                json!({}),
            ),
            "no_bottom_band",
        )];
    }
    let mut selected = bottom[0];
    let mut selected_key = rank(selected, max_height);
    for candidate in bottom.iter().skip(1) {
        let key = rank(candidate, max_height);
        if key > selected_key {
            selected = candidate;
            selected_key = key;
        }
    }
    let mut details = base(selected);
    details["candidates"] = Value::Array(
        bottom
            .iter()
            .take(5)
            .map(|candidate| base(candidate))
            .collect(),
    );

    // Candidat étroit : l'OCR ne peut jamais autoriser un recadrage, il
    // qualifie seulement la revue (logo fixe, sous-titre, nature inconnue).
    if selected.width_frac < LOGO_MAX_WIDTH {
        let (evidence, verdict) = ocr_verdict(ocr, selected, source_height);
        if let Some(evidence) = &evidence {
            details["ocr"] = evidence.to_json();
        }
        if matches!(verdict, Some(OcrVerdict::LogoOnly)) {
            return vec![tagged_decision(
                Decision::review(
                    "A2",
                    "comp",
                    "zone basse étroite, texte du logo source uniquement : jamais recadré",
                    0.55,
                    details,
                ),
                "narrow_logo_only",
            )];
        }
        if matches!(verdict, Some(OcrVerdict::Changing)) {
            return vec![tagged_decision(
                Decision::noop(
                    "A2",
                    "comp",
                    "zone basse étroite, texte changeant : sous-titre probable, pas une bannière",
                    0.55,
                    details,
                ),
                "narrow_changing_text",
            )];
        }
        if matches!(verdict, Some(OcrVerdict::Confirmed)) {
            return vec![tagged_decision(
                Decision::review(
                    "A2",
                    "comp",
                    "zone basse étroite, texte persistant : logo ou watermark fixe, jamais recadré",
                    0.55,
                    details,
                ),
                "narrow_persistent_text",
            )];
        }
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                format!(
                    "zone basse étroite ({:.0}% de largeur), logo probable",
                    selected.width_frac * 100.0
                ),
                0.5,
                details,
            ),
            "narrow_band",
        )];
    }
    // Garde-fous durs : l'OCR ne peut pas les contourner, donc on l'évite
    // quand la décision est déjà prise.
    if selected.height_src > max_height {
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                format!(
                    "zone basse haute ({} px), décor statique probable",
                    selected.height_src
                ),
                0.4,
                details,
            ),
            "band_too_tall",
        )];
    }
    if selected.height_src < min_height {
        return vec![tagged_decision(
            Decision::noop(
                "A2",
                "comp",
                format!(
                    "zone basse trop fine ({} px), pas une bannière",
                    selected.height_src
                ),
                0.6,
                details,
            ),
            "band_too_thin",
        )];
    }
    if selected.persistence < BANNER_MIN_PERSISTENCE {
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                format!(
                    "bande basse non persistante ({:.0}%)",
                    selected.persistence * 100.0
                ),
                0.4,
                details,
            ),
            "band_not_persistent",
        )];
    }

    // R3 : l'OCR doit précéder le gate de largeur pour pouvoir confirmer une
    // bande basse partielle (35–50 %). Sans OCR ou sans texte confirmé, le
    // rejet « bannière partielle » reste identique.
    let (evidence, verdict) = ocr_verdict(ocr, selected, source_height);
    if let Some(evidence) = &evidence {
        details["ocr"] = evidence.to_json();
    }
    let ocr_confirmed = matches!(verdict, Some(OcrVerdict::Confirmed));
    if matches!(verdict, Some(OcrVerdict::LogoOnly)) {
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                "texte du logo source uniquement, pas une bannière ; pas de recadrage",
                0.55,
                details,
            ),
            "logo_only",
        )];
    }
    if matches!(verdict, Some(OcrVerdict::Changing)) {
        let dominance = evidence
            .as_ref()
            .map(|evidence| evidence.dominant_ratio * 100.0)
            .unwrap_or(0.0);
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                format!(
                    "texte changeant (dominance {dominance:.0}%), sous-titres probables ; \
                     pas de recadrage destructif"
                ),
                0.5,
                details,
            ),
            "changing_text",
        )];
    }
    let partial_width = selected.width_frac < BANNER_MIN_WIDTH;
    if partial_width && !(ocr_confirmed && selected.width_frac >= BANNER_MIN_WIDTH_OCR) {
        let ocr_note = match verdict {
            Some(OcrVerdict::Ambiguous) => "OCR ambigu",
            Some(OcrVerdict::Confirmed) => "OCR confirmé",
            Some(OcrVerdict::Changing) | Some(OcrVerdict::LogoOnly) => "veto OCR",
            Some(OcrVerdict::Sparse) | None => "OCR non confirmé",
        };
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                format!(
                    "largeur {:.0}% < {:.0}%, bannière partielle ({ocr_note})",
                    selected.width_frac * 100.0,
                    BANNER_MIN_WIDTH * 100.0
                ),
                0.5,
                details,
            ),
            "partial_width",
        )];
    }
    let geometry_unstable = selected.center_y_std > geom_std || selected.height_std > geom_std;
    let geometry_cap = geom_std * OCR_GEOM_OVERRIDE_FACTOR;
    let geometry_capped =
        selected.center_y_std > geometry_cap || selected.height_std > geometry_cap;
    if partial_width && geometry_unstable {
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                format!(
                    "bande basse partielle animée (centre ±{:.0} px, hauteur ±{:.0} px), \
                     géométrie non fiable",
                    selected.center_y_std, selected.height_std
                ),
                0.4,
                details,
            ),
            "partial_width_unstable_geometry",
        )];
    }
    if geometry_unstable && !(ocr_confirmed && !geometry_capped) {
        let reason = if ocr_confirmed {
            format!(
                "bande basse très instable (centre ±{:.0} px, hauteur ±{:.0} px), \
                 scale non fiable malgré le texte OCR",
                selected.center_y_std, selected.height_std
            )
        } else {
            format!(
                "bande basse animée (centre ±{:.0} px, hauteur ±{:.0} px), géométrie non fiable",
                selected.center_y_std, selected.height_std
            )
        };
        return vec![tagged_decision(
            Decision::review("A2", "comp", reason, 0.4, details),
            "geometry_unstable",
        )];
    }
    if selected.median_brightness < DARK_MEDIAN {
        if ocr_confirmed {
            if let Some(scale) = scale_target(selected, source_height, comp_height, margin) {
                details["scale_target"] = json!(scale);
                if scale > 300.0 {
                    return vec![tagged_decision(
                        Decision::review(
                            "A2",
                            "comp",
                            format!("scale {scale}% > 300%, zoom excessif"),
                            0.4,
                            details,
                        ),
                        "scale_excessive",
                    )];
                }
            }
            return vec![tagged_decision(
                Decision::review(
                    "A2",
                    "comp",
                    format!(
                        "bande basse sombre (médiane {:.0}), texte persistant confirmé par OCR ; \
                         revue avec scale proposé",
                        selected.median_brightness
                    ),
                    0.55,
                    details,
                ),
                "dark_banner_ocr_confirmed",
            )];
        }
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                format!(
                    "bande basse sombre (médiane {:.0}), contraste insuffisant",
                    selected.median_brightness
                ),
                0.4,
                details,
            ),
            "dark_banner",
        )];
    }
    if selected.temporal_std > ANIM_STD {
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                format!(
                    "bande basse animée (écart temporel {:.0}), géométrie non fiable",
                    selected.temporal_std
                ),
                0.4,
                details,
            ),
            "temporal_animation",
        )];
    }
    let active_src = source_height as f64 - selected.height_src as f64;
    if active_src <= 0.0 {
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                "bande basse plus haute que la source",
                0.4,
                details,
            ),
            "band_taller_than_source",
        )];
    }
    let scale = round_to(comp_height / active_src * 100.0 * margin, 1);
    if scale > 300.0 {
        details["scale_target"] = json!(scale);
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                format!("scale {scale}% > 300%, zoom excessif"),
                0.4,
                details,
            ),
            "scale_excessive",
        )];
    }
    details["scale_target"] = json!(scale);
    if partial_width {
        // R4 : la bbox OCR ne sert jamais au scale ; le padding de la bande
        // reste préservé par la formule historique.
        details["partial_width_ocr"] = json!(true);
        details["scale_basis"] = json!("band_height");
    }
    if matches!(verdict, Some(OcrVerdict::Ambiguous)) {
        return vec![tagged_decision(
            Decision::review(
                "A2",
                "comp",
                "preuve OCR ambiguë sur bande claire, recadrage refusé",
                0.5,
                details,
            ),
            "ocr_ambiguous",
        )];
    }
    let (reason, confidence, reason_code) = if ocr_confirmed {
        (
            format!(
                "bannière {} px, largeur {:.0}% -> {scale}%, texte persistant confirmé par OCR",
                selected.height_src,
                selected.width_frac * 100.0
            ),
            0.95,
            "banner_ocr_confirmed",
        )
    } else {
        (
            format!(
                "bannière {} px, largeur {:.0}% -> {scale}%",
                selected.height_src,
                selected.width_frac * 100.0
            ),
            0.9,
            "banner",
        )
    };
    vec![tagged_decision(
        Decision::apply("A2", "comp", reason, confidence, details),
        reason_code,
    )]
}

fn scale_target(
    candidate: &BandCandidate,
    source_height: u32,
    comp_height: f64,
    margin: f64,
) -> Option<f64> {
    let active_src = source_height as f64 - candidate.height_src as f64;
    (active_src > 0.0).then(|| round_to(comp_height / active_src * 100.0 * margin, 1))
}

fn ocr_verdict(
    ocr: Option<&dyn OcrEvidenceSource>,
    candidate: &BandCandidate,
    source_height: u32,
) -> (Option<A2OcrEvidence>, Option<OcrVerdict>) {
    let evidence = ocr.and_then(|gate| gate.evidence(candidate));
    let verdict = evidence
        .as_ref()
        .map(|evidence| classify_ocr(evidence, source_height));
    (evidence, verdict)
}

fn classify_ocr(evidence: &A2OcrEvidence, source_height: u32) -> OcrVerdict {
    if evidence.logo_only {
        // Un logo caché par un habillage déclaré n'est pas visible dans
        // l'export : le veto « logo seul » serait un faux positif.
        return if evidence.logo_hidden_by_overlay {
            OcrVerdict::Sparse
        } else {
            OcrVerdict::LogoOnly
        };
    }
    if evidence.text_persistence < A2_OCR_TEXT_PERSISTENCE {
        return OcrVerdict::Sparse;
    }
    let y_limit = A2_OCR_Y_DRIFT_1080 * source_height as f64 / 1080.0;
    let confirmed = evidence.dominant_ratio >= A2_OCR_DOMINANT_RATIO
        && evidence.y_drift_px <= y_limit
        && evidence.score >= A2_OCR_SCORE
        && evidence.overlap >= A2_OCR_OVERLAP
        && evidence.coverage_x >= A2_OCR_COVERAGE_X;
    if confirmed {
        return OcrVerdict::Confirmed;
    }
    if evidence.dominant_ratio < A2_OCR_CHANGING_RATIO {
        return OcrVerdict::Changing;
    }
    OcrVerdict::Ambiguous
}

#[derive(Debug, Clone)]
struct SampleDetection {
    normalized: String,
    text: String,
    score: f64,
    bbox: [i64; 4],
}

/// PP-OCR découpe parfois une ligne en mots ou groupes de mots. Sans fusion,
/// un mot constant (« PHRASE ») dominerait à tort des sous-titres changeants.
/// On regroupe donc les boîtes d'une même ligne, dans l'ordre de lecture.
fn merge_lines(detections: Vec<SampleDetection>) -> Vec<SampleDetection> {
    let mut lines: Vec<Vec<SampleDetection>> = Vec::new();
    for detection in detections {
        match lines
            .iter_mut()
            .find(|line| same_line(line[0].bbox, detection.bbox))
        {
            Some(line) => line.push(detection),
            None => lines.push(vec![detection]),
        }
    }
    let mut merged = Vec::new();
    for mut line in lines {
        line.sort_by_key(|detection| detection.bbox[0]);
        let mut current = line.remove(0);
        for detection in line {
            let gap = detection.bbox[0] - (current.bbox[0] + current.bbox[2]);
            let max_height = current.bbox[3].max(detection.bbox[3]) as f64;
            if gap as f64 <= 0.8 * max_height {
                current.text = format!("{} {}", current.text, detection.text);
                current.normalized = normalize_text(&current.text);
                current.score = current.score.min(detection.score);
                current.bbox = union_bbox(current.bbox, detection.bbox);
            } else {
                merged.push(current);
                current = detection;
            }
        }
        merged.push(current);
    }
    merged.sort_by_key(|detection| detection.bbox[1]);
    merged
}

fn same_line(left: [i64; 4], right: [i64; 4]) -> bool {
    let left_center = left[1] as f64 + left[3] as f64 / 2.0;
    let right_center = right[1] as f64 + right[3] as f64 / 2.0;
    let min_height = left[3].min(right[3]).max(1) as f64;
    let max_height = left[3].max(right[3]).max(1) as f64;
    // Un logo de hauteur très différente peut partager l'axe vertical du
    // bandeau sans appartenir à la même ligne de texte (UNDOC / bannière).
    if max_height / min_height > 1.35 {
        return false;
    }
    let intersection = (left[1] + left[3]).min(right[1] + right[3]) - left[1].max(right[1]);
    let overlap = intersection.max(0) as f64 / min_height;
    (left_center - right_center).abs() <= 0.5 * min_height && overlap >= 0.5
}

fn union_bbox(left: [i64; 4], right: [i64; 4]) -> [i64; 4] {
    let x0 = left[0].min(right[0]);
    let y0 = left[1].min(right[1]);
    let x1 = (left[0] + left[2]).max(right[0] + right[2]);
    let y1 = (left[1] + left[3]).max(right[1] + right[3]);
    [x0, y0, x1 - x0, y1 - y0]
}

struct TextGroup {
    text: String,
    samples: Vec<usize>,
    count: usize,
    scores: Vec<f64>,
    boxes: Vec<[i64; 4]>,
}

fn group_bbox(group: &TextGroup) -> [i64; 4] {
    group
        .boxes
        .iter()
        .copied()
        .reduce(union_bbox)
        .unwrap_or([0, 0, 0, 0])
}

fn group_coverage(group: &TextGroup, candidate_width: f64) -> f64 {
    let bbox = group_bbox(group);
    (bbox[2] as f64 / candidate_width.max(1.0)).min(1.0)
}

fn group_samples(samples: &[Vec<SampleDetection>]) -> HashMap<String, TextGroup> {
    let mut groups: HashMap<String, TextGroup> = HashMap::new();
    for (index, detections) in samples.iter().enumerate() {
        let mut seen: Vec<&str> = Vec::new();
        for detection in detections {
            if seen.contains(&detection.normalized.as_str()) {
                continue;
            }
            seen.push(&detection.normalized);
            let group = groups
                .entry(detection.normalized.clone())
                .or_insert_with(|| TextGroup {
                    text: detection.text.clone(),
                    samples: Vec::new(),
                    count: 0,
                    scores: Vec::new(),
                    boxes: Vec::new(),
                });
            group.samples.push(index);
            group.count += 1;
            group.scores.push(detection.score);
            group.boxes.push(detection.bbox);
        }
    }
    groups
}

/// Tri déterministe : nombre d'échantillons, puis largeur couverte (un
/// fragment fréquent ne doit pas masquer la ligne complète), puis texte.
fn rank_groups(groups: &HashMap<String, TextGroup>, candidate_width: f64) -> Vec<&TextGroup> {
    let mut ranked: Vec<&TextGroup> = groups.values().collect();
    ranked.sort_by(|left, right| {
        right
            .samples
            .len()
            .cmp(&left.samples.len())
            .then_with(|| {
                group_coverage(right, candidate_width)
                    .total_cmp(&group_coverage(left, candidate_width))
            })
            .then_with(|| left.text.cmp(&right.text))
    });
    ranked
}

fn top_texts(groups: &HashMap<String, TextGroup>, candidate_width: f64) -> Vec<A2OcrText> {
    rank_groups(groups, candidate_width)
        .iter()
        .take(3)
        .map(|group| A2OcrText {
            text: group.text.clone(),
            samples: group.samples.len(),
            coverage_x: round_to(group_coverage(group, candidate_width), 4),
        })
        .collect()
}

/// Une détection est du logo source quand elle est majoritairement contenue
/// dans la bbox du prior. Un texte de bannière qui chevauche partiellement le
/// logo n'est donc pas retiré.
fn detection_is_logo(bbox: [i64; 4], prior: &SourceLogoPrior) -> bool {
    let [x, y, width, height] = bbox;
    let x1 = x + width;
    let y1 = y + height;
    let intersection_width = x1.min(prior.bbox[2] as i64) - x.max(prior.bbox[0] as i64);
    let intersection_height = y1.min(prior.bbox[3] as i64) - y.max(prior.bbox[1] as i64);
    let intersection = (intersection_width.max(0) * intersection_height.max(0)) as f64;
    let area = (width.max(1) * height.max(1)) as f64;
    intersection / area >= A2_OCR_LOGO_OVERLAP
}

#[allow(clippy::too_many_arguments)]
fn detect_ocr_sample(
    det: &mut DetEngine,
    rec: &mut RecEngine,
    frame: &BgrFrame,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    candidate: &BandCandidate,
    time: f64,
) -> Result<(usize, Vec<SampleDetection>)> {
    let crop = frame.crop(
        x0 as usize,
        y0 as usize,
        (x1 - x0) as usize,
        (y1 - y0) as usize,
    );
    let boxes = det.detect(&crop)?;
    let texts = rec.recognize(&crop, &boxes)?;
    let mut detections = Vec::new();
    for ((text, score), det_box) in texts.into_iter().zip(boxes.iter()) {
        let clean = text.trim();
        let normalized = normalize_text(clean);
        if score < A2_OCR_MIN_SCORE || normalized.chars().count() < A2_OCR_MIN_TEXT_LEN {
            continue;
        }
        let [bx1, by1, bx2, by2] = det_box.bbox;
        let bbox = [bx1 + x0, by1 + y0, bx2 - bx1, by2 - by1];
        if box_overlap(bbox, candidate) <= 0.0 {
            continue;
        }
        detections.push(SampleDetection {
            normalized,
            text: clean.to_string(),
            score,
            bbox,
        });
        tracing::debug!(
            time,
            text = %clean,
            score,
            bbox = ?bbox,
            "A2 OCR détection"
        );
    }
    let count = detections.len();
    Ok((count, merge_lines(detections)))
}

enum ExtractedOcrFrame<'a> {
    Shared(Rc<BgrFrame>),
    Borrowed(&'a BgrFrame),
    Owned(BgrFrame),
}

impl ExtractedOcrFrame<'_> {
    fn frame(&self) -> &BgrFrame {
        match self {
            Self::Shared(frame) => frame,
            Self::Borrowed(frame) => frame,
            Self::Owned(frame) => frame,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_ocr_evidence(
    video: &Path,
    ffmpeg: &Path,
    specs: &VideoSpecs,
    candidate: &BandCandidate,
    options: &A2OcrOptions,
    logo_prior: Option<&SourceLogoPrior>,
    logo_coverage: LogoOverlayCoverage,
    frames: Option<&FrameCache>,
    preloaded_frames: Option<&PrecomputedOcrFrames>,
    runtime: &Mutex<A2OcrRuntime>,
) -> Result<A2OcrEvidence> {
    let started = Instant::now();
    let x0 = (candidate.x0_src - A2_OCR_MARGIN_PX).max(0);
    let x1 = (candidate.x1_src + A2_OCR_MARGIN_PX).min(specs.width as i64);
    let y0 = (candidate.y0_src - A2_OCR_MARGIN_PX).max(0);
    let y1 = (candidate.y1_src + A2_OCR_MARGIN_PX).min(specs.height as i64);
    if x1 <= x0 || y1 - y0 < A2_OCR_MIN_CROP_HEIGHT {
        anyhow::bail!(
            "crop A2 trop petit: {}x{}",
            (x1 - x0).max(0),
            (y1 - y0).max(0)
        );
    }

    // Le décodage ffmpeg peut être long : il s'exécute hors du verrou du
    // runtime OCR pour ne pas sérialiser les autres appelants.
    let mut extracted_frames: Vec<Option<ExtractedOcrFrame<'_>>> =
        Vec::with_capacity(A2_OCR_SAMPLES);
    let mut frame_errors = 0usize;
    if let Some(cache) = frames {
        for index in 0..A2_OCR_SAMPLES {
            let time = sample_time(specs.duration_s, index);
            match cache.frame(ffmpeg, index) {
                Ok(Some(frame)) => {
                    extracted_frames.push(Some(ExtractedOcrFrame::Shared(frame)));
                }
                Ok(None) => {
                    frame_errors += 1;
                    extracted_frames.push(None);
                }
                Err(error) => {
                    tracing::warn!(time, error = %error, "extraction de frame A2 OCR en échec");
                    frame_errors += 1;
                    extracted_frames.push(None);
                }
            }
        }
    } else if let Some(preloaded) = preloaded_frames {
        for index in 0..A2_OCR_SAMPLES {
            match preloaded.frames.get(index).and_then(|frame| frame.as_ref()) {
                Some(frame) => {
                    extracted_frames.push(Some(ExtractedOcrFrame::Borrowed(frame)));
                }
                None => {
                    frame_errors += 1;
                    extracted_frames.push(None);
                }
            }
        }
    } else if options.frame_workers <= 1 {
        for index in 0..A2_OCR_SAMPLES {
            let time = sample_time(specs.duration_s, index);
            match grab_frame(
                ffmpeg,
                video,
                time,
                specs.width as usize,
                specs.height as usize,
            ) {
                Ok(Some(frame)) => {
                    extracted_frames.push(Some(ExtractedOcrFrame::Owned(frame)));
                }
                Ok(None) => {
                    frame_errors += 1;
                    extracted_frames.push(None);
                }
                Err(error) => {
                    tracing::warn!(time, error = %error, "extraction de frame A2 OCR en échec");
                    frame_errors += 1;
                    extracted_frames.push(None);
                }
            }
        }
    } else {
        let indices: Vec<usize> = (0..A2_OCR_SAMPLES).collect();
        let extracted = parallel_map(&indices, options.frame_workers, |_, index| {
            let time = sample_time(specs.duration_s, *index);
            let result = grab_frame(
                ffmpeg,
                video,
                time,
                specs.width as usize,
                specs.height as usize,
            );
            (*index, time, result)
        });
        for (_index, time, result) in extracted {
            match result {
                Ok(Some(frame)) => {
                    extracted_frames.push(Some(ExtractedOcrFrame::Owned(frame)));
                }
                Ok(None) => {
                    frame_errors += 1;
                    extracted_frames.push(None);
                }
                Err(error) => {
                    tracing::warn!(time, error = %error, "extraction de frame A2 OCR en échec");
                    frame_errors += 1;
                    extracted_frames.push(None);
                }
            }
        }
    }
    let available = extracted_frames
        .iter()
        .filter(|frame| frame.is_some())
        .count();
    if available < A2_OCR_MIN_FRAMES {
        anyhow::bail!(
            "frames A2 OCR insuffisantes: {}/{} ({} erreur(s))",
            available,
            A2_OCR_SAMPLES,
            frame_errors
        );
    }

    let mut runtime_guard = runtime
        .lock()
        .map_err(|_| anyhow::anyhow!("verrou OCR A2 empoisonné"))?;
    let (det, rec) = runtime_guard.engines().with_context(|| {
        format!(
            "ouverture des modèles A2 OCR {} / {}",
            options.det_model.display(),
            options.rec_model.display()
        )
    })?;

    let mut samples: Vec<Vec<SampleDetection>> = Vec::with_capacity(available);
    let mut detections_total = 0usize;
    for (index, frame) in extracted_frames.iter().enumerate() {
        let Some(frame) = frame else {
            continue;
        };
        let time = sample_time(specs.duration_s, index);
        let (count, lines) =
            detect_ocr_sample(det, rec, frame.frame(), x0, y0, x1, y1, candidate, time)?;
        detections_total += count;
        samples.push(lines);
    }

    let mut banner_samples: Vec<Vec<SampleDetection>> = Vec::with_capacity(samples.len());
    let mut logo_samples: Vec<Vec<SampleDetection>> = Vec::with_capacity(samples.len());
    let mut logo_detections_total = 0usize;
    for detections in &samples {
        let mut banner = Vec::new();
        let mut logo = Vec::new();
        for detection in detections {
            if logo_prior.is_some_and(|prior| detection_is_logo(detection.bbox, prior)) {
                logo_detections_total += 1;
                logo.push(detection.clone());
            } else {
                banner.push(detection.clone());
            }
        }
        banner_samples.push(banner);
        logo_samples.push(logo);
    }
    let total = samples.len();
    let samples_with_text = banner_samples
        .iter()
        .filter(|detections| !detections.is_empty())
        .count();
    let text_persistence = samples_with_text as f64 / total as f64;
    let groups = group_samples(&banner_samples);
    let logo_groups = group_samples(&logo_samples);
    for group in groups.values() {
        tracing::debug!(
            text = %group.text,
            samples = group.samples.len(),
            count = group.count,
            "A2 OCR groupe"
        );
    }
    let candidate_width = (candidate.x1_src - candidate.x0_src).max(1) as f64;
    let ranked = rank_groups(&groups, candidate_width);
    let texts = top_texts(&groups, candidate_width);
    let logo_texts = top_texts(&logo_groups, candidate_width);
    let logo_only = logo_detections_total > 0 && samples_with_text == 0;
    let dominant = ranked.first().copied();
    let (dominant_text, dominant_bbox, dominant_ratio, y_drift_px, score, overlap, coverage_x) =
        match dominant {
            Some(group) => {
                let ratio = group.samples.len() as f64 / total as f64;
                let centers = group
                    .boxes
                    .iter()
                    .map(|bbox| bbox[1] as f64 + bbox[3] as f64 / 2.0)
                    .collect::<Vec<_>>();
                let y_min = centers.iter().copied().reduce(f64::min).unwrap_or(0.0);
                let y_max = centers.iter().copied().reduce(f64::max).unwrap_or(0.0);
                let score = median(group.scores.clone());
                let overlaps = group
                    .boxes
                    .iter()
                    .map(|bbox| box_overlap(*bbox, candidate))
                    .collect::<Vec<_>>();
                let overlap = median(overlaps);
                (
                    group.text.clone(),
                    group_bbox(group),
                    ratio,
                    y_max - y_min,
                    score,
                    overlap,
                    group_coverage(group, candidate_width),
                )
            }
            None => (String::new(), [0, 0, 0, 0], 0.0, 0.0, 0.0, 0.0, 0.0),
        };
    Ok(A2OcrEvidence {
        samples: total,
        samples_with_text,
        detections_total,
        frame_errors,
        dominant_text,
        dominant_bbox,
        texts,
        logo_texts,
        logo_detections_total,
        logo_only,
        logo_visible_samples: logo_coverage.visible,
        logo_overlay_samples: logo_coverage.hidden,
        logo_hidden_by_overlay: logo_coverage.is_hidden(),
        logo_tracking: logo_prior.is_some(),
        text_persistence: round_to(text_persistence, 4),
        dominant_ratio: round_to(dominant_ratio, 4),
        y_drift_px: round_to(y_drift_px, 1),
        score: round_to(score, 3),
        overlap: round_to(overlap, 4),
        coverage_x: round_to(coverage_x, 4),
        timing_ms: started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
    })
}

fn median(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    if values.len() % 2 == 0 {
        (values[middle - 1] + values[middle]) / 2.0
    } else {
        values[middle]
    }
}

/// Intersection sur la plus petite boîte : 1,0 quand la détection est
/// entièrement dans le candidat, 0,0 quand elle est entièrement dehors.
fn box_overlap(detection: [i64; 4], candidate: &BandCandidate) -> f64 {
    let [x, y, width, height] = detection;
    let intersection_width = (x + width).min(candidate.x1_src) - x.max(candidate.x0_src);
    let intersection_height = (y + height).min(candidate.y1_src) - y.max(candidate.y0_src);
    let intersection = (intersection_width.max(0) * intersection_height.max(0)) as f64;
    let detection_area = (width.max(1) * height.max(1)) as f64;
    let candidate_area = ((candidate.x1_src - candidate.x0_src).max(1)
        * (candidate.y1_src - candidate.y0_src).max(1)) as f64;
    if detection_area <= 0.0 || candidate_area <= 0.0 {
        0.0
    } else {
        intersection / detection_area.min(candidate_area)
    }
}

fn plausible(candidate: &BandCandidate, min_height: i64, max_height: i64) -> bool {
    (min_height..=max_height).contains(&candidate.height_src)
        && candidate.width_frac >= LOGO_MAX_WIDTH
        && candidate.persistence >= BANNER_MIN_PERSISTENCE
        && candidate.aspect >= 3.0
}

fn rank(candidate: &BandCandidate, max_height: i64) -> (bool, i64, f64, f64) {
    (
        candidate.width_frac >= BANNER_MIN_WIDTH,
        candidate.height_src.min(max_height),
        candidate.persistence,
        candidate.width_frac,
    )
}

fn base(candidate: &BandCandidate) -> Value {
    let mut object = Map::new();
    object.insert(
        "bbox".into(),
        json!([
            candidate.x0_src,
            candidate.y0_src,
            candidate.x1_src,
            candidate.y1_src
        ]),
    );
    object.insert("height".into(), json!(candidate.height_src));
    object.insert("width_frac".into(), json!(candidate.width_frac));
    object.insert("persistence".into(), json!(candidate.persistence));
    object.insert("zone".into(), json!(candidate.zone));
    object.insert("center_x_frac".into(), json!(candidate.center_x_frac));
    object.insert("aspect".into(), json!(candidate.aspect));
    object.insert(
        "median_brightness".into(),
        json!(candidate.median_brightness),
    );
    object.insert("temporal_std".into(), json!(candidate.temporal_std));
    object.insert("center_y_std".into(), json!(candidate.center_y_std));
    object.insert("height_std".into(), json!(candidate.height_std));
    object.insert("source".into(), json!(candidate.source));
    Value::Object(object)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate() -> BandCandidate {
        BandCandidate {
            y0_src: 928,
            y1_src: 1032,
            height_src: 104,
            x0_src: 422,
            x1_src: 1498,
            width_frac: 0.56,
            center_x_frac: 0.5,
            center_y_frac: 0.91,
            aspect: 10.0,
            persistence: 1.0,
            median_brightness: 255.0,
            mean_brightness: 255.0,
            temporal_std: 0.0,
            center_y_std: 0.0,
            height_std: 0.0,
            n_frames: 5,
            zone: "bottom",
            source: "bright",
        }
    }

    fn segment(scale: f64) -> Segment {
        Segment {
            name: "Segment 1".into(),
            layer_id: 10,
            parent: None,
            start: 0.0,
            end: 10.0,
            source: Some("clip.mp4".into()),
            anchor: [960.0, 0.0, 0.0],
            scale,
            scale_y: scale,
            position: [540.0, 0.0, 0.0],
            position_keys: Vec::new(),
            scale_keys: Vec::new(),
            anchor_keys: Vec::new(),
            comp_x: 540.0,
            parent_dy: 0.0,
            null_parent: false,
            parent_keyframed: false,
            rotated: false,
        }
    }

    struct FakeGate(Option<A2OcrEvidence>);

    impl OcrEvidenceSource for FakeGate {
        fn evidence(&self, _candidate: &BandCandidate) -> Option<A2OcrEvidence> {
            self.0.clone()
        }
    }

    fn confirmed_evidence() -> A2OcrEvidence {
        A2OcrEvidence {
            samples: 12,
            samples_with_text: 12,
            detections_total: 12,
            frame_errors: 0,
            dominant_text: "BANDEAU FIXE".into(),
            dominant_bbox: [0, 0, 100, 40],
            texts: vec![A2OcrText {
                text: "BANDEAU FIXE".into(),
                samples: 12,
                coverage_x: 0.8,
            }],
            logo_texts: Vec::new(),
            logo_detections_total: 0,
            logo_only: false,
            logo_visible_samples: 0,
            logo_overlay_samples: 0,
            logo_hidden_by_overlay: false,
            logo_tracking: false,
            text_persistence: 1.0,
            dominant_ratio: 1.0,
            y_drift_px: 2.0,
            score: 0.98,
            overlap: 1.0,
            coverage_x: 0.8,
            timing_ms: 10,
        }
    }

    fn sample_detection(text: &str, bbox: [i64; 4]) -> SampleDetection {
        SampleDetection {
            normalized: normalize_text(text),
            text: text.into(),
            score: 0.9,
            bbox,
        }
    }

    #[test]
    fn line_fragments_are_merged_in_reading_order() {
        let merged = merge_lines(vec![
            sample_detection("PHRASE", [568, 1595, 300, 77]),
            sample_detection("PREMIERE", [210, 1592, 372, 80]),
        ]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].text, "PREMIERE PHRASE");
        assert_eq!(merged[0].normalized, "premierephrase");
        assert_eq!(merged[0].bbox, [210, 1592, 658, 80]);
    }

    #[test]
    fn taller_logo_is_not_merged_with_banner_text() {
        let merged = merge_lines(vec![
            sample_detection("UNDOC", [98, 967, 196, 60]),
            sample_detection("FAUX CLIENTS", [316, 978, 907, 38]),
        ]);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn stacked_lines_are_not_merged() {
        let merged = merge_lines(vec![
            sample_detection("LIGNE UN", [100, 1500, 400, 60]),
            sample_detection("LIGNE DEUX", [100, 1600, 400, 60]),
        ]);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn distant_boxes_on_the_same_line_are_not_merged() {
        let merged = merge_lines(vec![
            sample_detection("GAUCHE", [0, 100, 100, 50]),
            sample_detection("DROITE", [300, 100, 100, 50]),
        ]);
        assert_eq!(merged.len(), 2);
    }

    fn decide_with_evidence(
        candidate: BandCandidate,
        source_height: u32,
        evidence: Option<A2OcrEvidence>,
    ) -> Decision {
        let gate = FakeGate(evidence);
        decide_impl(&[], &[candidate], source_height, 1920.0, 1.05, Some(&gate))
            .into_iter()
            .next()
            .unwrap()
    }

    #[test]
    fn logo_only_evidence_is_reviewed_not_applied() {
        let mut evidence = confirmed_evidence();
        evidence.logo_tracking = true;
        evidence.logo_only = true;
        evidence.logo_detections_total = 12;
        evidence.logo_texts = evidence.texts.clone();
        evidence.texts.clear();
        let decision = decide_with_evidence(candidate(), 1080, Some(evidence));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("logo source"));
    }

    #[test]
    fn logo_only_hidden_by_overlay_does_not_veto() {
        let mut evidence = confirmed_evidence();
        evidence.logo_tracking = true;
        evidence.logo_only = true;
        evidence.logo_hidden_by_overlay = true;
        evidence.logo_visible_samples = 12;
        evidence.logo_overlay_samples = 12;
        evidence.logo_detections_total = 12;
        evidence.logo_texts = evidence.texts.clone();
        evidence.texts.clear();
        let decision = decide_with_evidence(candidate(), 1080, Some(evidence));
        assert_eq!(decision.action, crate::post::model::Action::Apply);
    }

    #[test]
    fn logo_keys_are_absent_without_a_prior() {
        let evidence = confirmed_evidence().to_json();
        assert!(evidence.get("logo_texts").is_none());
        assert!(evidence.get("logo_detections_total").is_none());
        assert!(evidence.get("logo_only").is_none());
        assert!(evidence.get("logo_visible_samples").is_none());
        assert!(evidence.get("logo_overlay_samples").is_none());
        assert!(evidence.get("logo_hidden_by_overlay").is_none());
    }

    #[test]
    fn logo_overlay_hides_the_logo_in_the_composition() {
        use crate::post::overlay::OverlayRegion;
        let prior = source_logo_prior();
        let segment = logo_segment();
        let mask = OverlayMask {
            comp_width: 1080,
            comp_height: 1920,
            regions: vec![OverlayRegion {
                name: "habillage.png".into(),
                layer_id: 42,
                start_s: 0.0,
                end_s: 10.0,
                bbox_xywh: [160.0, 1520.0, 380.0, 330.0],
                opaque_pixels: 1000,
                kind: "image".into(),
            }],
            skipped: Vec::new(),
        };
        let details = source_logo_details(
            &prior,
            [120.0, 856.0, 1204.0, 1008.0],
            &[segment],
            &meta(),
            Some(&mask),
        )
        .unwrap();
        assert_eq!(details["visible_in_comp"], json!(false));
        assert_eq!(details["hidden_by_overlay"], json!(true));
        assert!((details["overlay_covered"].as_f64().unwrap() - 1.0).abs() < 0.01);
    }

    #[test]
    fn logo_hidden_by_overlay_requires_all_visible_samples() {
        use crate::post::overlay::OverlayRegion;
        let prior = source_logo_prior();
        let segment = logo_segment();
        let mask = OverlayMask {
            comp_width: 1080,
            comp_height: 1920,
            regions: vec![OverlayRegion {
                name: "habillage.png".into(),
                layer_id: 42,
                start_s: 0.0,
                end_s: 10.0,
                bbox_xywh: [160.0, 1520.0, 380.0, 330.0],
                opaque_pixels: 1000,
                kind: "image".into(),
            }],
            skipped: Vec::new(),
        };
        let coverage = logo_overlay_coverage(&prior, &[segment], &meta(), Some(&mask), 10.0);
        assert_eq!(coverage.visible, A2_OCR_SAMPLES);
        assert_eq!(coverage.hidden, A2_OCR_SAMPLES);
        assert!(coverage.is_hidden());
    }

    #[test]
    fn logo_visible_samples_do_not_imply_hidden_without_overlay() {
        let prior = source_logo_prior();
        let segment = logo_segment();
        let coverage = logo_overlay_coverage(&prior, &[segment], &meta(), None, 10.0);
        assert_eq!(coverage.visible, A2_OCR_SAMPLES);
        assert_eq!(coverage.hidden, 0);
        assert!(!coverage.is_hidden());
    }

    #[test]
    fn logo_text_must_be_mostly_inside_the_prior() {
        let prior = source_logo_prior();
        assert!(detection_is_logo([141, 899, 110, 57], &prior));
        assert!(!detection_is_logo([313, 978, 900, 38], &prior));
    }

    fn logo_segment() -> Segment {
        let mut segment = segment(180.0);
        segment.anchor = [300.0, 0.0, 0.0];
        segment
    }

    fn meta() -> CompMeta {
        CompMeta {
            id: "2".into(),
            width: 1080,
            height: 1920,
            fps: 25.0,
            duration: 10.0,
            n_layers: 1,
            n_segments: 1,
        }
    }

    fn source_logo_prior() -> SourceLogoPrior {
        SourceLogoPrior {
            name: "66 Minutes".into(),
            channel: "M6".into(),
            position: "bottom_left".into(),
            bbox: [91.0, 846.0, 298.0, 1026.0],
            variants: Vec::new(),
        }
    }

    #[test]
    fn source_logo_overlap_is_documented_without_changing_action() {
        let prior = source_logo_prior();
        let details = source_logo_details(
            &prior,
            [120.0, 856.0, 1204.0, 1008.0],
            &[segment(180.0)],
            &meta(),
            None,
        )
        .unwrap();
        assert_eq!(details["name"], "66 Minutes");
        assert_eq!(details["logo_in_candidate"], 0.726);
        assert_eq!(details["visible_in_comp"], false);

        let mut decisions = vec![Decision::apply(
            "A2",
            "comp",
            "bannière test",
            0.9,
            json!({"bbox": [120, 856, 1204, 1008]}),
        )];
        annotate_source_logo(&mut decisions, &prior, &[segment(180.0)], &meta(), None);
        assert_eq!(decisions[0].action, crate::post::model::Action::Apply);
        assert_eq!(decisions[0].details["source_logo"]["name"], "66 Minutes");
    }

    #[test]
    fn source_logo_visibility_uses_the_project_transform() {
        let mut segment = segment(180.0);
        segment.anchor = [0.0, 0.0, 0.0];
        segment.position = [0.0, 0.0, 0.0];
        segment.comp_x = 0.0;
        let details = source_logo_details(
            &source_logo_prior(),
            [120.0, 856.0, 1204.0, 1008.0],
            &[segment],
            &meta(),
            None,
        )
        .unwrap();
        assert_eq!(details["visible_in_comp"], true);
        assert_eq!(details["visible_ratio"], 1.0);
        assert!(details["projected_bbox"].is_array());
    }

    #[test]
    fn source_logo_rotation_skips_visibility() {
        let mut segment = segment(180.0);
        segment.rotated = true;
        let details = source_logo_details(
            &source_logo_prior(),
            [120.0, 856.0, 1204.0, 1008.0],
            &[segment],
            &meta(),
            None,
        )
        .unwrap();
        assert_eq!(details["projection"], "unsupported");
        assert!(details.get("visible_in_comp").is_none());
    }

    #[test]
    fn source_logo_outside_candidate_is_not_added() {
        let prior = source_logo_prior();
        let mut decisions = vec![Decision::apply(
            "A2",
            "comp",
            "bannière test",
            0.9,
            json!({"bbox": [600, 900, 1200, 1000]}),
        )];
        annotate_source_logo(&mut decisions, &prior, &[segment(180.0)], &meta(), None);
        assert!(decisions[0].details.get("source_logo").is_none());
    }

    #[test]
    fn confirmed_text_overrides_moderate_geometry() {
        let mut candidate = candidate();
        candidate.center_y_std = 15.0;
        candidate.height_std = 20.0;
        let decision = decide_with_evidence(candidate, 1080, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Apply);
        assert!(decision.details["ocr"].is_object());
        assert_eq!(decision.details["scale_target"], 206.6);
    }

    #[test]
    fn confirmed_text_does_not_override_extreme_geometry() {
        let mut candidate = candidate();
        candidate.center_y_std = 40.0;
        candidate.height_std = 40.0;
        let decision = decide_with_evidence(candidate, 1080, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("très instable"));
    }

    #[test]
    fn confirmed_text_does_not_override_temporal_animation() {
        let mut candidate = candidate();
        candidate.temporal_std = 60.0;
        let decision = decide_with_evidence(candidate, 1080, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("écart temporel"));
    }

    #[test]
    fn ocr_thresholds_reject_each_weak_signal() {
        type Mutation = fn(&mut A2OcrEvidence);
        let cases: [(Mutation, OcrVerdict); 5] = [
            (|e| e.coverage_x = 0.1, OcrVerdict::Ambiguous),
            (|e| e.y_drift_px = 20.0, OcrVerdict::Ambiguous),
            (|e| e.score = 0.7, OcrVerdict::Ambiguous),
            (|e| e.overlap = 0.4, OcrVerdict::Ambiguous),
            (|e| e.text_persistence = 0.5, OcrVerdict::Sparse),
        ];
        for (mutate, expected) in cases {
            let mut evidence = confirmed_evidence();
            mutate(&mut evidence);
            assert_eq!(classify_ocr(&evidence, 1080), expected);
        }
    }

    #[test]
    fn no_text_never_vetoes() {
        let mut evidence = confirmed_evidence();
        evidence.samples_with_text = 0;
        evidence.text_persistence = 0.0;
        evidence.dominant_ratio = 0.0;
        assert_eq!(classify_ocr(&evidence, 1080), OcrVerdict::Sparse);
    }

    #[test]
    fn sparse_text_does_not_become_changing() {
        let mut evidence = confirmed_evidence();
        evidence.text_persistence = 0.5;
        evidence.dominant_ratio = 0.2;
        assert_eq!(classify_ocr(&evidence, 1080), OcrVerdict::Sparse);
    }

    #[test]
    fn sparse_text_keeps_the_current_apply() {
        let mut evidence = confirmed_evidence();
        evidence.text_persistence = 0.4;
        evidence.dominant_ratio = 0.2;
        let decision = decide_with_evidence(candidate(), 1080, Some(evidence));
        assert_eq!(decision.action, crate::post::model::Action::Apply);
        assert!(decision.details["ocr"].is_object());
    }

    #[test]
    fn y_drift_limit_scales_with_source_height() {
        let mut evidence = confirmed_evidence();
        evidence.y_drift_px = 8.0;
        assert_eq!(classify_ocr(&evidence, 720), OcrVerdict::Confirmed);
        evidence.y_drift_px = 9.0;
        assert_eq!(classify_ocr(&evidence, 720), OcrVerdict::Ambiguous);
    }

    #[test]
    fn confirmed_dark_banner_is_reviewed_with_scale() {
        let mut candidate = candidate();
        candidate.median_brightness = 37.0;
        let decision = decide_with_evidence(candidate, 1080, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("sombre"));
        assert_eq!(decision.details["scale_target"], 206.6);
        assert!(decision.details["ocr"].is_object());
    }

    #[test]
    fn changing_text_vetoes_an_otherwise_valid_banner() {
        let mut evidence = confirmed_evidence();
        evidence.text_persistence = 0.9;
        evidence.dominant_ratio = 0.3;
        let decision = decide_with_evidence(candidate(), 1080, Some(evidence));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("texte changeant"));
    }

    #[test]
    fn ambiguous_text_downgrades_apply_to_review() {
        let mut evidence = confirmed_evidence();
        evidence.dominant_ratio = 0.7;
        let decision = decide_with_evidence(candidate(), 1080, Some(evidence));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("ambiguë"));
    }

    #[test]
    fn narrow_confirmed_text_is_a_logo_review() {
        let mut candidate = candidate();
        candidate.width_frac = 0.2;
        let decision = decide_with_evidence(candidate, 1080, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("logo"));
    }

    #[test]
    fn narrow_changing_text_is_a_noop() {
        let mut candidate = candidate();
        candidate.width_frac = 0.2;
        let mut evidence = confirmed_evidence();
        evidence.dominant_ratio = 0.3;
        let decision = decide_with_evidence(candidate, 1080, Some(evidence));
        assert_eq!(decision.action, crate::post::model::Action::Noop);
        assert!(decision.reason.contains("sous-titre"));
    }

    #[test]
    fn confirmed_text_with_excessive_scale_is_reviewed() {
        let mut candidate = candidate();
        candidate.height_src = 100;
        let decision = decide_with_evidence(candidate, 720, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("zoom excessif"));
    }

    #[test]
    fn confirmed_text_applies_partial_width() {
        // Given: une bande basse de 40 % et un texte persistant confirmé.
        // When:  A2 évalue le candidat.
        // Then:  l'apply est autorisé et la formule reste basée sur la bande.
        let mut candidate = candidate();
        candidate.width_frac = 0.4;
        let decision = decide_with_evidence(candidate, 1080, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Apply);
        assert_eq!(decision.details["partial_width_ocr"], true);
        assert_eq!(decision.details["scale_basis"], "band_height");
        assert_eq!(decision.details["scale_target"], 206.6);
    }

    #[test]
    fn partial_width_without_ocr_is_reviewed() {
        let mut candidate = candidate();
        candidate.width_frac = 0.4;
        let decision = decide_with_evidence(candidate, 1080, None);
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("partielle"));
        assert!(decision.details.get("ocr").is_none());
    }

    #[test]
    fn partial_width_sparse_text_is_reviewed() {
        let mut candidate = candidate();
        candidate.width_frac = 0.4;
        let mut evidence = confirmed_evidence();
        evidence.text_persistence = 0.4;
        evidence.dominant_ratio = 0.2;
        let decision = decide_with_evidence(candidate, 1080, Some(evidence));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("OCR non confirmé"));
    }

    #[test]
    fn partial_width_changing_text_is_reviewed() {
        let mut candidate = candidate();
        candidate.width_frac = 0.4;
        let mut evidence = confirmed_evidence();
        evidence.text_persistence = 0.9;
        evidence.dominant_ratio = 0.3;
        let decision = decide_with_evidence(candidate, 1080, Some(evidence));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("texte changeant"));
    }

    #[test]
    fn partial_width_logo_only_is_reviewed() {
        let mut candidate = candidate();
        candidate.width_frac = 0.4;
        let mut evidence = confirmed_evidence();
        evidence.logo_tracking = true;
        evidence.logo_only = true;
        evidence.logo_detections_total = 12;
        evidence.logo_texts = evidence.texts.clone();
        evidence.texts.clear();
        let decision = decide_with_evidence(candidate, 1080, Some(evidence));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("logo source"));
    }

    #[test]
    fn partial_width_below_ocr_threshold_stays_logo_review() {
        let mut candidate = candidate();
        candidate.width_frac = 0.34;
        let decision = decide_with_evidence(candidate, 1080, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("logo"));
    }

    #[test]
    fn partial_width_non_persistent_is_reviewed() {
        let mut candidate = candidate();
        candidate.width_frac = 0.4;
        candidate.persistence = 0.5;
        let decision = decide_with_evidence(candidate, 1080, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("non persistante"));
    }

    #[test]
    fn partial_width_unstable_geometry_is_reviewed() {
        let mut candidate = candidate();
        candidate.width_frac = 0.4;
        candidate.center_y_std = 15.0;
        let decision = decide_with_evidence(candidate, 1080, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("partielle animée"));
    }

    #[test]
    fn partial_width_dark_banner_is_reviewed_with_scale() {
        let mut candidate = candidate();
        candidate.width_frac = 0.4;
        candidate.median_brightness = 37.0;
        let decision = decide_with_evidence(candidate, 1080, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("sombre"));
        assert_eq!(decision.details["scale_target"], 206.6);
    }

    #[test]
    fn partial_width_temporal_animation_is_reviewed() {
        let mut candidate = candidate();
        candidate.width_frac = 0.4;
        candidate.temporal_std = 60.0;
        let decision = decide_with_evidence(candidate, 1080, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("écart temporel"));
    }

    #[test]
    fn partial_width_excessive_scale_is_reviewed() {
        let mut candidate = candidate();
        candidate.width_frac = 0.4;
        candidate.height_src = 100;
        let decision = decide_with_evidence(candidate, 720, Some(confirmed_evidence()));
        assert_eq!(decision.action, crate::post::model::Action::Review);
        assert!(decision.reason.contains("zoom excessif"));
    }

    #[test]
    fn top_partial_width_is_reviewed() {
        let mut candidate = candidate();
        candidate.zone = "top";
        candidate.width_frac = 0.4;
        candidate.y0_src = 40;
        candidate.y1_src = 144;
        let decisions = decide_from_candidates(&[], &[candidate], 1080, 1920.0, 1.05);
        assert_eq!(decisions[0].action, crate::post::model::Action::Review);
        assert!(decisions[0].reason.contains("bande haute"));
    }

    #[test]
    fn absent_ocr_keeps_the_current_apply() {
        let decision = decide_with_evidence(candidate(), 1080, None);
        assert_eq!(decision.action, crate::post::model::Action::Apply);
        assert!(decision.details.get("ocr").is_none());
    }

    #[test]
    fn heterogeneous_scales_are_reviewed() {
        let decisions = decide_from_candidates(
            &[segment(180.0), segment(200.0)],
            &[candidate()],
            1080,
            1920.0,
            1.05,
        );
        assert_eq!(decisions[0].action, crate::post::model::Action::Review);
        assert!(decisions[0].reason.contains("hétérogènes"));
    }

    #[test]
    fn clear_full_width_bottom_banner_is_applied() {
        let decisions = decide_from_candidates(&[], &[candidate()], 1080, 1920.0, 1.05);
        assert_eq!(decisions.len(), 1);
        assert_eq!(decisions[0].action, crate::post::model::Action::Apply);
        assert_eq!(decisions[0].details["scale_target"], 206.6);
    }

    #[test]
    fn banner_scale_uses_source_height() {
        let mut candidate = candidate();
        candidate.height_src = 40;
        let decisions = decide_from_candidates(&[], &[candidate], 720, 1920.0, 1.05);
        assert_eq!(decisions[0].action, crate::post::model::Action::Apply);
        assert_eq!(decisions[0].details["scale_target"], 296.5);
    }

    #[test]
    fn top_band_is_reviewed() {
        let mut candidate = candidate();
        candidate.zone = "top";
        candidate.y0_src = 40;
        candidate.y1_src = 144;
        let decisions = decide_from_candidates(&[], &[candidate], 1080, 1920.0, 1.05);
        assert_eq!(decisions[0].action, crate::post::model::Action::Review);
        assert!(decisions[0].reason.contains("bande haute"));
    }

    #[test]
    fn dark_banner_is_reviewed() {
        let mut candidate = candidate();
        candidate.median_brightness = 30.0;
        let decisions = decide_from_candidates(&[], &[candidate], 1080, 1920.0, 1.05);
        assert_eq!(decisions[0].action, crate::post::model::Action::Review);
        assert!(decisions[0].reason.contains("sombre"));
    }

    #[test]
    fn moving_banner_is_reviewed() {
        let mut candidate = candidate();
        candidate.center_y_std = 40.0;
        let decisions = decide_from_candidates(&[], &[candidate], 1080, 1920.0, 1.05);
        assert_eq!(decisions[0].action, crate::post::model::Action::Review);
        assert!(decisions[0].reason.contains("animée"));
    }

    fn decision(action: Action, reason: &str, details: Value) -> Decision {
        Decision::new("A2", action, "comp", reason, 0.4, details)
    }

    fn ocr_verification_json() -> Value {
        json!({
            "text_persistence": 1.0,
            "dominant_ratio": 1.0,
            "score": 0.9,
        })
    }

    #[test]
    fn triage_noops_only_far_from_banner_range() {
        // Given: un décor bas sans OCR, cible 347 % puis 243 %.
        // When:  le triage conservateur s'applique.
        // Then:  seule la cible hors 190–300 % devient noop.
        let mut far = decision(
            Action::Review,
            "zone basse haute (500 px), décor statique probable",
            json!({
                "height": 500.0,
                "bbox": [0, 580, 1920, 500],
                "reason_code": "band_too_tall",
            }),
        );
        let mut near = decision(
            Action::Review,
            "zone basse haute (250 px), décor statique probable",
            json!({
                "height": 250.0,
                "bbox": [0, 830, 1920, 250],
                "reason_code": "band_too_tall",
            }),
        );
        triage_reviews(std::slice::from_mut(&mut far), 1080, 1920.0, 1.05);
        triage_reviews(std::slice::from_mut(&mut near), 1080, 1920.0, 1.05);
        assert_eq!(far.action, Action::Noop);
        assert_eq!(far.details["triage"], "decor_bas_hors_bande");
        assert_eq!(near.action, Action::Review);
    }

    #[test]
    fn triage_keeps_logo_confirmed_in_review() {
        // Given: un logo étroit confirmé (texte persistant) et un logo seul.
        // When:  le triage s'applique.
        // Then:  seul le logo seul devient noop.
        let mut confirmed = decision(
            Action::Review,
            "zone basse étroite, texte persistant : logo ou watermark fixe, jamais recadré",
            json!({
                "height": 116.0,
                "width_frac": 0.16,
                "ocr": {},
                "reason_code": "narrow_persistent_text",
            }),
        );
        let mut logo_only = decision(
            Action::Review,
            "zone basse étroite, texte du logo source uniquement : jamais recadré",
            json!({
                "height": 116.0,
                "width_frac": 0.16,
                "ocr": {},
                "reason_code": "narrow_logo_only",
            }),
        );
        triage_reviews(std::slice::from_mut(&mut confirmed), 1080, 1920.0, 1.05);
        triage_reviews(std::slice::from_mut(&mut logo_only), 1080, 1920.0, 1.05);
        assert_eq!(confirmed.action, Action::Review);
        assert_eq!(logo_only.action, Action::Noop);
    }

    #[test]
    fn triage_promotes_stable_dark_banner_only() {
        // Given: une bande sombre confirmée stable (cible 200 %) et une instable.
        // When:  le triage s'applique.
        // Then:  seule la stable devient apply.
        let mut stable = decision(
            Action::Review,
            "bande basse sombre (104), texte persistant confirmé par OCR ; revue avec scale proposé",
            json!({
                "height": 104.0,
                "scale_target": 200.0,
                "center_y_std": 2.0,
                "height_std": 3.0,
                "ocr": ocr_verification_json(),
                "reason_code": "dark_banner_ocr_confirmed",
            }),
        );
        let mut unstable = decision(
            Action::Review,
            "bande basse sombre (104), texte persistant confirmé par OCR ; revue avec scale proposé",
            json!({
                "height": 104.0,
                "scale_target": 200.0,
                "center_y_std": 40.0,
                "height_std": 3.0,
                "ocr": ocr_verification_json(),
                "reason_code": "dark_banner_ocr_confirmed",
            }),
        );
        triage_reviews(std::slice::from_mut(&mut stable), 1080, 1920.0, 1.05);
        triage_reviews(std::slice::from_mut(&mut unstable), 1080, 1920.0, 1.05);
        assert_eq!(stable.action, Action::Apply);
        assert_eq!(unstable.action, Action::Review);
    }

    #[test]
    fn triage_keeps_dark_banner_without_full_ocr_evidence() {
        // Given: un motif de bande sombre confirmée mais une preuve OCR
        // incomplète (ni dominant_ratio ni score).
        // When:  le triage s'applique.
        // Then:  la revue est conservée, jamais promue en apply.
        let mut incomplete = decision(
            Action::Review,
            "bande basse sombre (104), texte persistant confirmé par OCR ; revue avec scale proposé",
            json!({
                "height": 104.0,
                "scale_target": 200.0,
                "center_y_std": 2.0,
                "height_std": 3.0,
                "ocr": {"text_persistence": 1.0},
                "reason_code": "dark_banner_ocr_confirmed",
            }),
        );
        triage_reviews(std::slice::from_mut(&mut incomplete), 1080, 1920.0, 1.05);
        assert_eq!(incomplete.action, Action::Review);
    }

    #[test]
    fn emission_prior_review_only_wins_over_banner_promotion() {
        // Given: les deux règles activées sur la même émission et une revue
        // de bandeau confirmée.
        // When:  le prior s'applique.
        // Then:  `review_only` est prioritaire, la décision reste en revue.
        let mut review = decision(
            Action::Review,
            "bande basse sombre (104), texte persistant confirmé par OCR ; revue avec scale proposé",
            json!({
                "height": 104.0,
                "scale_target": 200.0,
                "ocr": ocr_verification_json(),
                "reason_code": "dark_banner_ocr_confirmed",
            }),
        );
        apply_emission_prior(
            std::slice::from_mut(&mut review),
            A2EmissionPrior {
                review_only: true,
                review_banner_apply: true,
            },
            Some("Les Marseillais"),
        );
        assert_eq!(review.action, Action::Review);
    }

    #[test]
    fn emission_prior_can_downgrade_and_promote() {
        // Given: un apply A2 et une revue de bandeau confirmée à 200 %.
        // When:  le prior `review_only` puis `review_banner_apply` s'applique.
        // Then:  l'apply repasse en revue et la revue devient apply.
        let ocr = ocr_verification_json();
        let mut apply = decision(
            Action::Apply,
            "bannière 104 px, largeur 56% -> 200%, texte persistant confirmé par OCR",
            json!({
                "height": 104.0,
                "scale_target": 200.0,
                "ocr": ocr,
                "reason_code": "banner_ocr_confirmed",
            }),
        );
        let mut review = decision(
            Action::Review,
            "bande basse sombre (104), texte persistant confirmé par OCR ; revue avec scale proposé",
            json!({
                "height": 104.0,
                "scale_target": 200.0,
                "ocr": ocr,
                "reason_code": "dark_banner_ocr_confirmed",
            }),
        );
        apply_emission_prior(
            std::slice::from_mut(&mut apply),
            A2EmissionPrior {
                review_only: true,
                review_banner_apply: false,
            },
            Some("Les Marseillais"),
        );
        apply_emission_prior(
            std::slice::from_mut(&mut review),
            A2EmissionPrior {
                review_only: false,
                review_banner_apply: true,
            },
            Some("Un Jour Un Doc"),
        );
        assert_eq!(apply.action, Action::Review);
        assert_eq!(apply.details["emission_prior_rule"], "review_only");
        assert_eq!(review.action, Action::Apply);
        assert_eq!(review.details["emission_prior_rule"], "review_banner_apply");
    }

    #[test]
    fn triage_respects_review_only_marker() {
        // Given: une revue de bandeau stable qui serait promue par le triage.
        // When:  le prior `review_only` s'applique avant le triage.
        // Then:  la décision reste en revue et le marqueur est conservé.
        let mut review = decision(
            Action::Review,
            "bande basse sombre (104), texte persistant confirmé par OCR ; revue avec scale proposé",
            json!({
                "height": 104.0,
                "scale_target": 200.0,
                "center_y_std": 2.0,
                "height_std": 3.0,
                "ocr": ocr_verification_json(),
                "reason_code": "dark_banner_ocr_confirmed",
            }),
        );
        apply_emission_prior(
            std::slice::from_mut(&mut review),
            A2EmissionPrior {
                review_only: true,
                review_banner_apply: false,
            },
            Some("Les Marseillais"),
        );
        triage_reviews(std::slice::from_mut(&mut review), 1080, 1920.0, 1.05);
        assert_eq!(review.action, Action::Review);
        assert_eq!(review.details["emission_prior_rule"], "review_only");
        assert_eq!(review.details["emission_prior"], "Les Marseillais");
    }

    #[test]
    fn prior_before_triage_keeps_banner_attribution() {
        // Given: une revue de bandeau confirmée à 206,6 %.
        // When:  le prior `review_banner_apply` s'applique avant le triage.
        // Then:  la promotion est un apply et porte la règle du prior, pas
        //        seulement le marqueur heuristique du triage.
        let mut review = decision(
            Action::Review,
            "bande basse sombre (104), texte persistant confirmé par OCR ; revue avec scale proposé",
            json!({
                "height": 104.0,
                "scale_target": 206.6,
                "center_y_std": 2.0,
                "height_std": 3.0,
                "ocr": ocr_verification_json(),
                "reason_code": "dark_banner_ocr_confirmed",
            }),
        );
        apply_emission_prior(
            std::slice::from_mut(&mut review),
            A2EmissionPrior {
                review_only: false,
                review_banner_apply: true,
            },
            Some("Un Jour Un Doc"),
        );
        triage_reviews(std::slice::from_mut(&mut review), 1080, 1920.0, 1.05);
        assert_eq!(review.action, Action::Apply);
        assert_eq!(review.details["emission_prior_rule"], "review_banner_apply");
        assert!(review.details.get("triage").is_none());
    }

    #[test]
    fn triage_uses_structured_reason_code_instead_of_french_text() {
        let mut by_text = decision(
            Action::Review,
            "zone basse haute (500 px), décor statique probable",
            json!({"height": 500.0, "bbox": [0, 580, 1920, 500]}),
        );
        triage_reviews(std::slice::from_mut(&mut by_text), 1080, 1920.0, 1.05);
        assert_eq!(by_text.action, Action::Review);

        let mut by_code = decision(
            Action::Review,
            "libellé libre sans terme français historique",
            json!({
                "height": 500.0,
                "bbox": [0, 580, 1920, 500],
                "reason_code": "band_too_tall",
            }),
        );
        triage_reviews(std::slice::from_mut(&mut by_code), 1080, 1920.0, 1.05);
        assert_eq!(by_code.action, Action::Noop);
    }

    #[test]
    fn emission_prior_uses_structured_reason_code_instead_of_french_text() {
        let ocr = ocr_verification_json();
        let mut by_text = decision(
            Action::Review,
            "bande basse sombre (104), texte persistant confirmé par OCR ; revue avec scale proposé",
            json!({"height": 104.0, "scale_target": 200.0, "ocr": ocr}),
        );
        apply_emission_prior(
            std::slice::from_mut(&mut by_text),
            A2EmissionPrior {
                review_only: false,
                review_banner_apply: true,
            },
            Some("Un Jour Un Doc"),
        );
        assert_eq!(by_text.action, Action::Review);

        let mut by_code = decision(
            Action::Review,
            "libellé libre sans terme français historique",
            json!({
                "height": 104.0,
                "scale_target": 200.0,
                "reason_code": "banner_ocr_confirmed",
                "ocr": ocr,
            }),
        );
        apply_emission_prior(
            std::slice::from_mut(&mut by_code),
            A2EmissionPrior {
                review_only: false,
                review_banner_apply: true,
            },
            Some("Un Jour Un Doc"),
        );
        assert_eq!(by_code.action, Action::Apply);
    }

    fn dummy_ocr_options() -> A2OcrOptions {
        A2OcrOptions {
            det_model: PathBuf::from("missing-det.onnx"),
            rec_model: PathBuf::from("missing-rec.onnx"),
            onnxruntime: None,
            intra_threads: 1,
            device: ExecutionDevice::Cpu,
            cuda_lib_dirs: Vec::new(),
            auto_cuda_libs: false,
            hardware_lock: PathBuf::from("unused.lock"),
            frame_workers: 1,
        }
    }

    #[test]
    fn decide_a2_short_circuits_keyframed_and_heterogeneous_scales_before_ffmpeg() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ffmpeg-called");
        let ffmpeg = dir.path().join("ffmpeg");
        crate::test_support::write_executable(
            &ffmpeg,
            &format!("#!/bin/sh\n: > '{}'\nexit 1\n", marker.display()),
        );
        let video = dir.path().join("clip.mp4");
        std::fs::write(&video, b"video").unwrap();
        let specs = VideoSpecs {
            width: 1920,
            height: 1080,
            fps: 25.0,
            codec: "h264".into(),
            duration_s: 10.0,
            bit_rate: 0,
            size_bytes: 4,
        };
        let options = A2Options {
            margin: 1.05,
            band_threads: 1,
            ocr: None,
            triage: false,
            emission_prior: None,
            emission_name: None,
            logo_prior: None,
            overlay: None,
        };
        let runtime = Mutex::new(A2OcrRuntime::new(dummy_ocr_options()));

        let mut keyframed = segment(180.0);
        keyframed.position_keys.push(crate::post::ecproj::Keyframe {
            t: 0.0,
            v: [0.0, 0.0, 0.0],
        });
        let decisions = decide_a2(
            &[keyframed],
            Some(&video),
            &ffmpeg,
            Path::new("ffprobe"),
            &meta(),
            1080,
            &options,
            None,
            Some(&specs),
            None,
            None,
            &runtime,
        );
        assert_eq!(decisions[0].action, Action::Review);
        assert_eq!(decisions[0].details["reason_code"], "keyframed_segments");
        assert!(!marker.exists());

        let decisions = decide_a2(
            &[segment(180.0), segment(200.0)],
            Some(&video),
            &ffmpeg,
            Path::new("ffprobe"),
            &meta(),
            1080,
            &options,
            None,
            Some(&specs),
            None,
            None,
            &runtime,
        );
        assert_eq!(decisions[0].action, Action::Review);
        assert_eq!(decisions[0].details["reason_code"], "heterogeneous_scales");
        assert!(!marker.exists());
    }

    #[test]
    fn cuda_load_failure_releases_hardware_lock() {
        let dir = tempfile::tempdir().unwrap();
        let lock_path = dir.path().join("hardware.lock");
        let invalid_runtime = dir.path().join("libonnxruntime-invalid.so");
        std::fs::write(&invalid_runtime, b"not-an-onnxruntime").unwrap();
        let mut options = dummy_ocr_options();
        options.device = ExecutionDevice::Cuda;
        options.onnxruntime = Some(invalid_runtime);
        options.hardware_lock = lock_path.clone();
        let mut runtime = A2OcrRuntime::new(options);
        assert!(runtime.engines().is_err());
        assert!(runtime.lock.is_none());
        let reacquired = HardwareLock::acquire(&lock_path, false)
            .expect("le verrou matériel doit être libéré après un échec de chargement");
        drop(reacquired);
    }

    #[test]
    fn collect_ocr_evidence_does_not_hold_runtime_mutex_during_frame_decoding() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ffmpeg-started");
        let release = dir.path().join("ffmpeg-release");
        let ffmpeg = dir.path().join("ffmpeg");
        crate::test_support::write_executable(
            &ffmpeg,
            &format!(
                "#!/bin/sh\ntouch '{marker}'\nwhile [ ! -f '{release}' ]; do sleep 0.01; done\nexit 1\n",
                marker = marker.display(),
                release = release.display(),
            ),
        );
        let video = dir.path().join("clip.mp4");
        std::fs::write(&video, b"video").unwrap();
        let specs = VideoSpecs {
            width: 1920,
            height: 1080,
            fps: 25.0,
            codec: "h264".into(),
            duration_s: 10.0,
            bit_rate: 0,
            size_bytes: 5,
        };
        let options = dummy_ocr_options();
        let runtime = Mutex::new(A2OcrRuntime::new(options.clone()));
        let mut lock_free = false;
        let result = std::thread::scope(|scope| {
            let handle = scope.spawn(|| {
                let candidate = candidate();
                collect_ocr_evidence(
                    &video,
                    &ffmpeg,
                    &specs,
                    &candidate,
                    &options,
                    None,
                    LogoOverlayCoverage::default(),
                    None,
                    None,
                    &runtime,
                )
            });
            for _ in 0..500 {
                if marker.exists() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let started = marker.exists();
            if started {
                if let Ok(guard) = runtime.try_lock() {
                    drop(guard);
                    lock_free = true;
                }
            }
            let _ = std::fs::write(&release, b"go");
            let joined = handle.join().expect("thread OCR");
            assert!(started, "ffmpeg factice non lancé");
            joined
        });
        assert!(lock_free, "le mutex OCR était tenu pendant ffmpeg");
        assert!(result.is_err());
    }
}
