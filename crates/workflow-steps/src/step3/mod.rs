//! STEP3 : diarisation audio YAMNet Split + ECAPA-TDNN + AHC.
//!
//! Le contrat observable est celui de
//! `workflow_scripts/step3/run_audio_diarization_tpu.py` :
//!
//! - découverte récursive des vidéos et skip de `<stem>_audio.json` existant ;
//! - extraction PCM16 16 kHz mono par FFmpeg ;
//! - VAD YAMNet Split sur l'Edge TPU, fenêtres de 0,96 s et hop 0,48 s ;
//! - embeddings ECAPA-TDNN 192D sur CPU via ONNX Runtime ;
//! - AHC average, cosinus, seuil 0,32 et réassignation des locuteurs mineurs ;
//! - JSON streamé avec `speaker_stats` et une entrée par frame à 25 fps.
//!
//! `device = "cpu"` est un chemin de test explicite, jamais un repli
//! silencieux. Le chemin nominal exige le Coral.

pub mod cluster;
pub mod ecapa;
pub mod mel;
pub mod vad;
pub mod yamnet;

use crate::step3::cluster::{ClusterConfig, DiarizationSegment};
use crate::step3::ecapa::EcapaEngine;
use crate::step3::mel::{
    EcapaFrontend, MelMatrix, YamnetFrontend, ECAPA_SEGMENT_SAMPLES, SAMPLE_RATE,
    YAMNET_SEGMENT_SAMPLES,
};
use crate::step3::vad::{hop_for_overlap, postfilter, speech_segments, window_starts};
use crate::step3::yamnet::YamnetEngine;
use anyhow::{bail, Context, Result};
use chrono::Local;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Instant;
use walkdir::WalkDir;
use workflow_core::{Config, HardwareLock};
use workflow_schema::round::round_to;

use crate::template;

const DEFAULT_FPS: f64 = 25.0;
const VIDEO_EXTENSIONS: [&str; 5] = ["mp4", "avi", "mov", "mkv", "webm"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step3Device {
    Tpu,
    Cpu,
}

impl Step3Device {
    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "tpu" | "coral" => Ok(Self::Tpu),
            "cpu" | "xnnpack" => Ok(Self::Cpu),
            other => bail!("device STEP3 inconnu: {other} (attendu tpu ou cpu)"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Step3Options {
    pub input_dir: PathBuf,
    pub force: bool,
    pub device: Step3Device,
    pub require_edgetpu: bool,
    pub yamnet_split: bool,
    pub yamnet: PathBuf,
    pub yamnet_fallback: PathBuf,
    pub mel_matrix: PathBuf,
    pub ecapa: PathBuf,
    pub tflite: PathBuf,
    pub edgetpu: PathBuf,
    pub onnxruntime: Option<PathBuf>,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub ffmpeg_threads: u32,
    pub cpu_threads: i32,
    pub vad_threshold: f32,
    pub hop_overlap: f64,
    pub median_filter_size: usize,
    pub hangover_sec: f64,
    pub embedding_stride: usize,
    pub adaptive_stride: bool,
    pub adaptive_threshold: usize,
    pub clustering_threshold: f64,
    pub min_speaker_speech_duration: f64,
    pub ecapa_batch_size: usize,
    pub lock_path: Option<PathBuf>,
    pub logs_dir: Option<PathBuf>,
    pub skip_preserved_mov: bool,
    pub preserved_mov_names: Vec<String>,
    /// Préfixes actifs du bypass direct (SDM + archive-only).
    pub bypass: template::Bypass,
}

impl Step3Options {
    pub fn from_config(config: &Config, input_dir: PathBuf) -> Result<Self> {
        let step = &config.steps.step3;
        let resolved = config.resolved_paths();
        let models = &resolved.models;
        let resolve_model = |path: &PathBuf| -> PathBuf {
            if path.is_absolute() {
                path.clone()
            } else {
                models.join(path)
            }
        };
        let preserved_mov_names = if config.steps.step1.preserved_mov_names.is_empty() {
            vec!["m6+.mov".to_string()]
        } else {
            config.steps.step1.preserved_mov_names.clone()
        };
        Ok(Self {
            input_dir,
            force: false,
            device: Step3Device::parse(&step.device)?,
            require_edgetpu: step.require_edgetpu,
            yamnet_split: step.yamnet_split,
            yamnet: resolve_model(&step.yamnet),
            yamnet_fallback: resolve_model(&step.yamnet_fallback),
            mel_matrix: resolve_model(&step.mel_matrix),
            ecapa: resolve_model(&step.ecapa),
            tflite: step.tflite.clone(),
            edgetpu: step.edgetpu.clone(),
            onnxruntime: step
                .onnxruntime
                .clone()
                .filter(|path| !path.as_os_str().is_empty()),
            ffmpeg: step.ffmpeg.clone(),
            ffprobe: step.ffprobe.clone(),
            ffmpeg_threads: step.ffmpeg_threads,
            cpu_threads: i32::try_from(step.cpu_threads).unwrap_or(i32::MAX),
            vad_threshold: step.vad_threshold as f32,
            hop_overlap: step.hop_overlap,
            median_filter_size: step.median_filter_size as usize,
            hangover_sec: step.hangover_sec,
            embedding_stride: step.embedding_stride as usize,
            adaptive_stride: step.adaptive_stride,
            adaptive_threshold: step.adaptive_threshold as usize,
            clustering_threshold: step.clustering_threshold,
            min_speaker_speech_duration: step.min_speaker_speech_duration,
            ecapa_batch_size: step.ecapa_batch_size as usize,
            lock_path: Some(config.hardware.lock_path.clone()),
            logs_dir: Some(resolved.logs.join("step3")),
            skip_preserved_mov: config.steps.step1.skip_preserved_mov,
            preserved_mov_names,
            bypass: if config.steps.step8.post.direct {
                template::Bypass::from_config(&config.steps.step8.post)
            } else {
                template::Bypass::default()
            },
        })
    }
}

#[derive(Debug, Serialize)]
pub struct Step3Failure {
    pub video: PathBuf,
    pub error: String,
}

#[derive(Debug, Serialize)]
pub struct Step3Report {
    pub total_videos: usize,
    pub processed: usize,
    pub skipped_existing: usize,
    pub skipped_no_audio: usize,
    pub skipped_preserved: usize,
    pub skipped_template: usize,
    pub failures: Vec<Step3Failure>,
}

impl Step3Report {
    pub fn success(&self) -> bool {
        self.failures.is_empty()
    }
}

struct Step3Logger {
    file: Option<Mutex<BufWriter<File>>>,
}

impl Step3Logger {
    fn new(dir: Option<&Path>) -> Result<Self> {
        let file = if let Some(dir) = dir {
            fs::create_dir_all(dir)
                .with_context(|| format!("création du journal STEP3: {}", dir.display()))?;
            let name = format!(
                "tpu_audio_diarization_{}.log",
                Local::now().format("%Y%m%d_%H%M%S")
            );
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join(&name))
                .with_context(|| format!("ouverture du journal STEP3: {name}"))?;
            Some(Mutex::new(BufWriter::new(file)))
        } else {
            None
        };
        Ok(Self { file })
    }

    fn line(&self, args: fmt::Arguments<'_>) {
        println!("{args}");
        let _ = std::io::stdout().flush();
        if let Some(file) = &self.file {
            if let Ok(mut writer) = file.lock() {
                let stamp = Local::now().format("%Y-%m-%d %H:%M:%S");
                let _ = writeln!(writer, "{stamp} - INFO - {args}");
                let _ = writer.flush();
            }
        }
    }
}

struct VideoOutcome {
    segments: usize,
    frames: i64,
    elapsed: std::time::Duration,
}

/// Exécute STEP3 sur `options.input_dir`.
pub fn run_step3(options: &Step3Options) -> Result<Step3Report> {
    validate_options(options)?;
    let logger = Step3Logger::new(options.logs_dir.as_deref())?;
    logger.line(format_args!(
        "CONFIG: vad_threshold={}, hop_overlap={}, median_filter={}, hangover_sec={}",
        options.vad_threshold,
        options.hop_overlap,
        options.median_filter_size,
        options.hangover_sec
    ));
    logger.line(format_args!(
        "--- Démarrage de l'analyse Audio TPU (YAMNet INT8 - Audit Camille) ---"
    ));

    let mut skipped_existing = 0usize;
    let mut skipped_preserved = 0usize;
    let mut skipped_template = 0usize;
    let mut videos = Vec::new();
    for video in discover_videos(options)? {
        match options.bypass.probe(&options.ffprobe, &video) {
            Ok(Some(_)) => {
                logger.line(format_args!("SKIP_TEMPLATE: {}", video.display()));
                skipped_template += 1;
                continue;
            }
            Ok(None) => {}
            Err(error) => logger.line(format_args!(
                "WARN: sonde bypass impossible pour {}: {error:#}",
                video.display()
            )),
        }
        if is_preserved_media(&video, options) {
            logger.line(format_args!("SKIP_PRESERVED: {}", video.display()));
            skipped_preserved += 1;
            continue;
        }
        let output = audio_output_path(&video);
        if output.exists() && !options.force {
            logger.line(format_args!("SKIP_EXISTING: {}", video.display()));
            skipped_existing += 1;
            continue;
        }
        videos.push(video);
    }
    let total_videos = videos.len();
    logger.line(format_args!("TOTAL_VIDEOS_TO_PROCESS: {total_videos}"));
    if videos.is_empty() {
        logger.line(format_args!(
            "--- Analyse terminée. 0/{total_videos} réussie(s). ---"
        ));
        return Ok(Step3Report {
            total_videos,
            processed: 0,
            skipped_existing,
            skipped_no_audio: 0,
            skipped_preserved,
            skipped_template,
            failures: Vec::new(),
        });
    }

    let _lock = options
        .lock_path
        .as_ref()
        .map(|path| {
            HardwareLock::acquire(path, false).with_context(|| {
                format!(
                    "verrou matériel STEP3 indisponible: {} (une autre étape GPU/Coral tourne peut-être)",
                    path.display()
                )
            })
        })
        .transpose()?;

    let matrix = MelMatrix::load(&options.mel_matrix)?;
    let yamnet_frontend = YamnetFrontend::new(matrix)?;
    let ecapa_frontend = EcapaFrontend::new();
    let mut yamnet = YamnetEngine::load(
        options.device,
        &options.yamnet,
        &options.yamnet_fallback,
        &options.tflite,
        &options.edgetpu,
        options.cpu_threads,
    )?;
    if options.device == Step3Device::Tpu {
        if let Some(version) = yamnet.edgetpu_version() {
            logger.line(format_args!("Délégué Edge TPU actif: version {version}."));
        }
        logger.line(format_args!(
            "YAMNet Split Edge TPU chargé: {}",
            options.yamnet.display()
        ));
    } else {
        logger.line(format_args!(
            "YAMNet Split CPU chargé (test explicite): {}",
            options.yamnet_fallback.display()
        ));
    }
    let mut ecapa = EcapaEngine::load(&options.ecapa, options.onnxruntime.as_deref())?;

    let mut report = Step3Report {
        total_videos,
        processed: 0,
        skipped_existing,
        skipped_no_audio: 0,
        skipped_preserved,
        skipped_template,
        failures: Vec::new(),
    };
    for video in &videos {
        logger.line(format_args!(
            "PROCESSING_VIDEO: {}",
            video.file_name().unwrap_or_default().to_string_lossy()
        ));
        match process_video(
            video,
            options,
            &logger,
            &yamnet_frontend,
            &ecapa_frontend,
            &mut yamnet,
            &mut ecapa,
        ) {
            Ok(Some(result)) => {
                let output_name = audio_output_path(video)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                logger.line(format_args!(
                    "Succès: {output_name} créé ({} segments, {} frames, {:.2} s)",
                    result.segments,
                    result.frames,
                    result.elapsed.as_secs_f64()
                ));
                report.processed += 1;
            }
            Ok(None) => {
                logger.line(format_args!("SKIP_NO_AUDIO: {}", video.display()));
                report.skipped_no_audio += 1;
            }
            Err(error) => {
                let message = format!("{error:#}");
                logger.line(format_args!("Échec: {}: {message}", video.display()));
                report.failures.push(Step3Failure {
                    video: video.clone(),
                    error: message,
                });
            }
        }
    }
    logger.line(format_args!(
        "--- Analyse terminée. {}/{} réussie(s). ---",
        report.processed, report.total_videos
    ));
    Ok(report)
}

fn validate_options(options: &Step3Options) -> Result<()> {
    if !options.input_dir.is_dir() {
        bail!(
            "répertoire d'entrée introuvable: {}",
            options.input_dir.display()
        );
    }
    if !options.yamnet_split {
        bail!("STEP3 ne supporte que YAMNet Split (steps.step3.yamnet_split = true)");
    }
    if options.median_filter_size == 0 {
        bail!("median_filter_size doit être > 0");
    }
    if options.embedding_stride == 0 || options.adaptive_threshold == 0 {
        bail!("embedding_stride et adaptive_threshold doivent être > 0");
    }
    if options.ecapa_batch_size == 0 {
        bail!("ecapa_batch_size doit être > 0");
    }
    if !options.mel_matrix.is_file() {
        bail!("matrice mel introuvable: {}", options.mel_matrix.display());
    }
    if !options.ecapa.is_file() {
        bail!("modèle ECAPA introuvable: {}", options.ecapa.display());
    }
    if !options.tflite.is_file() {
        bail!(
            "bibliothèque TFLite introuvable: {}",
            options.tflite.display()
        );
    }
    match options.device {
        Step3Device::Tpu => {
            if !options.yamnet.is_file() {
                bail!("modèle YAMNet introuvable: {}", options.yamnet.display());
            }
            if !options.edgetpu.exists() {
                bail!(
                    "bibliothèque Edge TPU introuvable: {}",
                    options.edgetpu.display()
                );
            }
            if !options.require_edgetpu {
                bail!("STEP3 exige require_edgetpu = true pour le chemin nominal");
            }
        }
        Step3Device::Cpu => {
            if !options.yamnet_fallback.is_file() {
                bail!(
                    "modèle YAMNet CPU introuvable: {}",
                    options.yamnet_fallback.display()
                );
            }
        }
    }
    Ok(())
}

fn discover_videos(options: &Step3Options) -> Result<Vec<PathBuf>> {
    let mut videos = BTreeSet::new();
    for entry in WalkDir::new(&options.input_dir).follow_links(false) {
        let entry =
            entry.with_context(|| format!("parcours de {}", options.input_dir.display()))?;
        if !entry.path().is_file() {
            continue;
        }
        let extension = entry
            .path()
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase());
        if extension
            .as_deref()
            .is_some_and(|value| VIDEO_EXTENSIONS.contains(&value))
        {
            videos.insert(entry.path().to_path_buf());
        }
    }
    Ok(videos.into_iter().collect())
}

fn audio_output_path(video: &Path) -> PathBuf {
    let stem = video
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("audio");
    video.with_file_name(format!("{stem}_audio.json"))
}

fn is_preserved_media(video: &Path, options: &Step3Options) -> bool {
    crate::media::is_preserved_media_with(
        video,
        options.skip_preserved_mov,
        &options.preserved_mov_names,
        &options.ffprobe,
    )
}

fn process_video(
    video: &Path,
    options: &Step3Options,
    logger: &Step3Logger,
    yamnet_frontend: &YamnetFrontend,
    ecapa_frontend: &EcapaFrontend,
    yamnet: &mut YamnetEngine,
    ecapa: &mut EcapaEngine,
) -> Result<Option<VideoOutcome>> {
    let started = Instant::now();
    let audio_started = Instant::now();
    let Some(audio) = extract_audio(video, options)? else {
        return Ok(None);
    };
    log_stage(logger, "audio", audio_started, video);
    if audio.samples.is_empty() {
        return Ok(None);
    }
    let total_samples = audio.samples.len();
    let hop = hop_for_overlap(YAMNET_SEGMENT_SAMPLES, options.hop_overlap)?;
    let starts = window_starts(total_samples, YAMNET_SEGMENT_SAMPLES, hop);
    let hop_sec = hop as f64 / SAMPLE_RATE as f64;
    let mut probabilities = Vec::with_capacity(starts.len());
    if !starts.is_empty() {
        let logmel_started = Instant::now();
        let log_mel = yamnet_frontend.log_mel(&audio.samples);
        log_stage(logger, "yamnet_logmel", logmel_started, video);
        let patches = yamnet_frontend.patches(&log_mel, &starts);
        let patch_size = mel::YAMNET_PATCH_FRAMES * mel::YAMNET_MELS;
        let yamnet_started = Instant::now();
        let total_patches = starts.len();
        for (index, _) in starts.iter().enumerate() {
            let start = index * patch_size;
            probabilities.push(yamnet.infer_patch(&patches[start..start + patch_size])?);
            emit_yamnet_progress(index + 1, total_patches, video, logger);
        }
        log_stage(logger, "yamnet", yamnet_started, video);
    }
    let mask = postfilter(
        &probabilities,
        options.vad_threshold,
        hop_sec,
        options.hangover_sec,
        options.median_filter_size,
    );
    let segments = speech_segments(&starts, &mask);
    let speech_starts: Vec<usize> = starts
        .iter()
        .zip(mask.iter())
        .filter_map(|(start, selected)| selected.then_some(*start))
        .collect();
    logger.line(format_args!(
        "VAD: {} segments de parole détectés",
        segments.len()
    ));

    let ecapa_started = Instant::now();
    let embeddings = if segments.is_empty() {
        Vec::new()
    } else {
        extract_embeddings(
            &audio.samples,
            &speech_starts,
            options,
            logger,
            ecapa_frontend,
            ecapa,
            video,
        )?
    };
    log_stage(logger, "ecapa", ecapa_started, video);
    let clustering_started = Instant::now();
    let diarization = cluster::diarize(
        &embeddings,
        &segments,
        ClusterConfig {
            threshold: options.clustering_threshold,
            min_speaker_speech_duration: options.min_speaker_speech_duration,
        },
    )?;
    log_stage(logger, "clustering", clustering_started, video);
    let duration = audio
        .duration
        .max(total_samples as f64 / SAMPLE_RATE as f64);
    let output = audio_output_path(video);
    let json_started = Instant::now();
    write_audio_json(
        &output,
        video
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .as_ref(),
        &diarization,
        duration,
        audio.fps,
        logger,
    )?;
    log_stage(logger, "json_write", json_started, video);
    let total_frames = total_frames_for(duration, audio.fps, &diarization);
    Ok(Some(VideoOutcome {
        segments: diarization.len(),
        frames: total_frames,
        elapsed: started.elapsed(),
    }))
}

fn log_stage(logger: &Step3Logger, stage: &str, started: Instant, video: &Path) {
    logger.line(format_args!(
        "STAGE_TIMING: {stage}={:.1}ms video={}",
        started.elapsed().as_secs_f64() * 1000.0,
        video.file_name().unwrap_or_default().to_string_lossy()
    ));
}

/// Émet un jalon `YAMNET_PROGRESS` toutes les 50 fenêtres et sur la dernière.
fn emit_yamnet_progress(done: usize, total: usize, video: &Path, logger: &Step3Logger) {
    if total == 0 || (done % 50 != 0 && done != total) {
        return;
    }
    let percent = done * 100 / total;
    logger.line(format_args!(
        "YAMNET_PROGRESS: {done}/{total} patches ({percent}%) - {}",
        video.file_name().unwrap_or_default().to_string_lossy()
    ));
}

fn extract_embeddings(
    samples: &[i16],
    speech_starts: &[usize],
    options: &Step3Options,
    logger: &Step3Logger,
    frontend: &EcapaFrontend,
    ecapa: &mut EcapaEngine,
    video: &Path,
) -> Result<Vec<Vec<f32>>> {
    let stride = embedding_stride(options, speech_starts.len());
    let mut positions: Vec<usize> = (0..speech_starts.len()).step_by(stride).collect();
    if positions.last().copied() != Some(speech_starts.len() - 1) {
        positions.push(speech_starts.len() - 1);
    }
    let selected_starts: Vec<usize> = positions
        .iter()
        .map(|index| speech_starts[*index])
        .collect();
    logger.line(format_args!(
        "ECAPA-TDNN: extraction de {} d-vectors 192D (stride={}, {} fenêtres de parole)...",
        selected_starts.len(),
        stride,
        speech_starts.len()
    ));
    let mut selected_embeddings = Vec::with_capacity(selected_starts.len());
    let batch_size = options.ecapa_batch_size;
    let mut offset = 0;
    let mut logmel_ns = 0u128;
    let mut onnx_ns = 0u128;
    while offset < selected_starts.len() {
        let end = (offset + batch_size).min(selected_starts.len());
        let mut batch_mels =
            Vec::with_capacity((end - offset) * mel::ECAPA_MELS * mel::ECAPA_TARGET_FRAMES);
        let logmel_started = Instant::now();
        for start in &selected_starts[offset..end] {
            let center = *start + YAMNET_SEGMENT_SAMPLES / 2;
            let segment = extract_segment(samples, center);
            batch_mels.extend(frontend.log_mel(&segment)?);
        }
        logmel_ns += logmel_started.elapsed().as_nanos();
        let onnx_started = Instant::now();
        let batch_outputs = ecapa.infer(&batch_mels, end - offset)?;
        onnx_ns += onnx_started.elapsed().as_nanos();
        for chunk in batch_outputs.chunks_exact(192) {
            selected_embeddings.push(chunk.to_vec());
        }
        offset = end;
        let percent = offset * 100 / selected_starts.len().max(1);
        logger.line(format_args!(
            "ECAPA_PROGRESS: {offset}/{} embeddings ({percent}%) - {}",
            selected_starts.len(),
            video.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    logger.line(format_args!(
        "ECAPA_TIMING: logmel={:.1}ms onnx={:.1}ms - {}",
        logmel_ns as f64 / 1_000_000.0,
        onnx_ns as f64 / 1_000_000.0,
        video.file_name().unwrap_or_default().to_string_lossy()
    ));
    if stride == 1 {
        return Ok(selected_embeddings);
    }
    let nearest = nearest_indices(speech_starts, &selected_starts);
    Ok(nearest
        .into_iter()
        .map(|index| selected_embeddings[index].clone())
        .collect())
}

fn embedding_stride(options: &Step3Options, speech_windows: usize) -> usize {
    if options.adaptive_stride {
        if speech_windows >= options.adaptive_threshold {
            2
        } else {
            1
        }
    } else {
        options.embedding_stride.max(1)
    }
}

fn nearest_indices(all_times: &[usize], selected_times: &[usize]) -> Vec<usize> {
    if selected_times.is_empty() {
        return Vec::new();
    }
    all_times
        .iter()
        .map(|time| {
            let right = selected_times.partition_point(|value| *value < *time);
            let right = right.min(selected_times.len() - 1);
            let left = right.saturating_sub(1);
            if time.abs_diff(selected_times[left]) <= selected_times[right].abs_diff(*time) {
                left
            } else {
                right
            }
        })
        .collect()
}

fn extract_segment(samples: &[i16], center_sample: usize) -> Vec<i16> {
    let half = ECAPA_SEGMENT_SAMPLES / 2;
    let start = center_sample as isize - half as isize;
    let end = center_sample as isize + half as isize;
    let mut output = vec![0_i16; ECAPA_SEGMENT_SAMPLES];
    let source_start = start.max(0) as usize;
    let source_end = end.min(samples.len() as isize).max(0) as usize;
    if source_end > source_start {
        let destination_start = (source_start as isize - start) as usize;
        output[destination_start..destination_start + (source_end - source_start)]
            .copy_from_slice(&samples[source_start..source_end]);
    }
    output
}

#[derive(Debug)]
struct AudioData {
    samples: Vec<i16>,
    duration: f64,
    fps: f64,
}

struct AudioProbe {
    has_audio: bool,
    duration: Option<f64>,
    fps: f64,
}

fn extract_audio(video: &Path, options: &Step3Options) -> Result<Option<AudioData>> {
    let probe = probe_audio_media(video, &options.ffprobe)?;
    if !probe.has_audio {
        return Ok(None);
    }
    let mut command = Command::new(&options.ffmpeg);
    command
        .args(["-nostdin", "-v", "error"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if options.ffmpeg_threads > 0 {
        command
            .arg("-threads")
            .arg(options.ffmpeg_threads.to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .arg("-i")
        .arg(video)
        .args([
            "-vn",
            "-acodec",
            "pcm_s16le",
            "-ar",
            "16000",
            "-ac",
            "1",
            "-f",
            "s16le",
            "pipe:1",
        ])
        .spawn()
        .with_context(|| format!("lancement de FFmpeg pour {}", video.display()))?;
    let _guard = crate::process::ChildGuard::register(child.id());
    let mut stdout = child.stdout.take().context(format!(
        "stdout FFmpeg indisponible pour {}",
        video.display()
    ))?;
    let stderr = child.stderr.take().context(format!(
        "stderr FFmpeg indisponible pour {}",
        video.display()
    ))?;
    let stderr_handle = std::thread::spawn(move || {
        let mut stderr = stderr;
        let mut output = Vec::new();
        let _ = stderr.read_to_end(&mut output);
        output
    });

    let mut samples = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut pending: Option<u8> = None;
    let mut total_bytes = 0usize;
    let mut read_error = None;
    loop {
        match stdout.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                total_bytes += read;
                let mut index = 0usize;
                if let Some(byte) = pending.take() {
                    let sample = i16::from_le_bytes([byte, buffer[0]]);
                    samples.push(sample);
                    index = 1;
                }
                while index + 1 < read {
                    samples.push(i16::from_le_bytes([buffer[index], buffer[index + 1]]));
                    index += 2;
                }
                if index < read {
                    pending = Some(buffer[index]);
                }
            }
            Err(error) => {
                read_error = Some(error);
                break;
            }
        }
    }
    drop(stdout);
    if read_error.is_some() {
        let _ = child.kill();
    }
    let status = child.wait();
    let stderr = stderr_handle.join().unwrap_or_default();
    if let Some(error) = read_error {
        return Err(anyhow::anyhow!(
            "lecture du flux PCM FFmpeg pour {}: {error}",
            video.display()
        ));
    }
    let status = status.with_context(|| format!("attente de FFmpeg pour {}", video.display()))?;
    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr);
        if stderr.contains("does not contain any stream")
            || stderr.contains("Output file does not contain any stream")
            || stderr.contains("matches no streams")
        {
            return Ok(None);
        }
        bail!(
            "FFmpeg a échoué pour {} (code {}): {}",
            video.display(),
            status.code().unwrap_or(-1),
            stderr.trim()
        );
    }
    if total_bytes < 2 {
        return Ok(None);
    }
    if total_bytes % 2 != 0 {
        bail!("flux PCM16 tronqué pour {}", video.display());
    }
    let duration = probe
        .duration
        .unwrap_or_else(|| samples.len() as f64 / SAMPLE_RATE as f64);
    Ok(Some(AudioData {
        samples,
        duration,
        fps: probe.fps,
    }))
}

fn probe_audio_media(video: &Path, ffprobe: &Path) -> Result<AudioProbe> {
    let output = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type,r_frame_rate",
            "-of",
            "json",
        ])
        .arg(video)
        .output()
        .with_context(|| format!("ffprobe audio pour {}", video.display()))?;
    if !output.status.success() {
        // Laisser FFmpeg produire le diagnostic final.
        return Ok(AudioProbe {
            has_audio: true,
            duration: None,
            fps: DEFAULT_FPS,
        });
    }
    let payload: Value = serde_json::from_slice(&output.stdout).context("JSON ffprobe audio")?;
    let streams = payload
        .get("streams")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let has_audio = streams.iter().any(|stream| {
        stream
            .get("codec_type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind == "audio")
    });
    let fps = streams
        .iter()
        .find(|stream| {
            stream
                .get("codec_type")
                .and_then(Value::as_str)
                .is_some_and(|kind| kind == "video")
        })
        .and_then(|stream| stream.get("r_frame_rate").and_then(Value::as_str))
        .and_then(parse_frame_rate)
        .filter(|value| *value > 0.0 && value.is_finite())
        .unwrap_or(DEFAULT_FPS);
    let duration = payload
        .get("format")
        .and_then(|format| format.get("duration"))
        .and_then(Value::as_str)
        .and_then(|raw| raw.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0);
    Ok(AudioProbe {
        has_audio,
        duration,
        fps,
    })
}

fn parse_frame_rate(raw: &str) -> Option<f64> {
    let (numerator, denominator) = raw.split_once('/')?;
    let numerator: f64 = numerator.trim().parse().ok()?;
    let denominator: f64 = denominator.trim().parse().ok()?;
    if numerator <= 0.0 || denominator <= 0.0 {
        return None;
    }
    Some(numerator / denominator)
}

fn total_frames_for(duration: f64, fps: f64, diarization: &[DiarizationSegment]) -> i64 {
    let fps = if fps.is_finite() && fps > 0.0 {
        fps
    } else {
        DEFAULT_FPS
    };
    let mut total = if duration > 0.0 {
        (duration * fps).round_ties_even() as i64
    } else {
        -1
    };
    if total < 0 {
        let max_frame = diarization
            .iter()
            .map(|segment| (segment.end * fps) as i64)
            .max()
            .unwrap_or(0);
        total = max_frame;
    }
    total.max(1)
}

#[allow(clippy::too_many_arguments)]
fn write_audio_json(
    output: &Path,
    video_filename: &str,
    diarization: &[DiarizationSegment],
    duration: f64,
    fps: f64,
    logger: &Step3Logger,
) -> Result<()> {
    let fps = if fps.is_finite() && fps > 0.0 {
        fps
    } else {
        DEFAULT_FPS
    };
    let total_frames = total_frames_for(duration, fps, diarization);
    let total_frames_usize = usize::try_from(total_frames).context("total_frames négatif")?;
    let mut timeline: Vec<BTreeSet<String>> = vec![BTreeSet::new(); total_frames_usize];
    for segment in diarization {
        let start_frame = ((segment.start * fps) as i64).max(1);
        let end_frame = (segment.end * fps) as i64;
        if end_frame < 1 || end_frame < start_frame {
            continue;
        }
        let start = (start_frame - 1) as usize;
        let end = (end_frame - 1) as usize;
        for frame in start..=end {
            if let Some(labels) = timeline.get_mut(frame) {
                labels.insert(segment.speaker.clone());
            }
        }
    }
    let speaker_stats = speaker_stats(diarization);
    let (temp, file) = workflow_core::fsutil::create_hidden_temp(output)
        .with_context(|| format!("création du JSON audio près de {}", output.display()))?;
    let result = (|| -> Result<()> {
        let mut writer = BufWriter::new(file);
        write!(writer, "{{\n  \"video_filename\": ")?;
        serde_json::to_writer(&mut writer, &Value::String(video_filename.to_string()))?;
        write!(
            writer,
            ",\n  \"total_frames\": {total_frames},\n  \"fps\": "
        )?;
        serde_json::to_writer(&mut writer, &json!(fps))?;
        if !speaker_stats.is_empty() {
            write!(writer, ",\n  \"speaker_stats\": ")?;
            serde_json::to_writer(&mut writer, &speaker_stats)?;
        }
        write!(writer, ",\n  \"frames_analysis\": [\n")?;
        for frame in 1..=total_frames_usize {
            if frame > 1 {
                writeln!(writer, ",")?;
            }
            let labels: Vec<&str> = timeline[frame - 1].iter().map(String::as_str).collect();
            let timecode = round_to((frame - 1) as f64 / fps, 3);
            let payload = json!({
                "frame": frame,
                "audio_info": {
                    "is_speech_present": !labels.is_empty(),
                    "num_distinct_speakers_audio": labels.len(),
                    "active_speaker_labels": labels,
                    "timecode_sec": timecode,
                }
            });
            serde_json::to_writer(&mut writer, &payload)?;
            if frame % 500 == 0 || frame == total_frames_usize {
                let percent = frame * 100 / total_frames_usize.max(1);
                logger.line(format_args!(
                    "INTERNAL_PROGRESS: {frame}/{total_frames_usize} frames ({percent}%) - {video_filename}"
                ));
            }
        }
        write!(writer, "\n  ]\n}}\n")?;
        writer.flush().context("flush du JSON audio")?;
        writer
            .get_ref()
            .sync_all()
            .with_context(|| format!("synchronisation de {}", temp.display()))?;
        workflow_core::fsutil::publish(&temp, output)
            .with_context(|| format!("renommage atomique de {}", output.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn speaker_stats(diarization: &[DiarizationSegment]) -> Map<String, Value> {
    let mut times: BTreeMap<String, f64> = BTreeMap::new();
    for segment in diarization {
        *times.entry(segment.speaker.clone()).or_insert(0.0) += segment.end - segment.start;
    }
    let total: f64 = times.values().sum();
    let mut stats = Map::new();
    for (speaker, seconds) in times {
        let percentage = if total > 0.0 {
            round_to(seconds / total * 100.0, 1)
        } else {
            0.0
        };
        stats.insert(
            speaker,
            json!({
                "total_time_sec": round_to(seconds, 3),
                "percentage": percentage,
            }),
        );
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total_frames_uses_duration_rounding() {
        assert_eq!(total_frames_for(196.84, 25.0, &[]), 4921);
        assert_eq!(total_frames_for(0.0, 25.0, &[]), 1);
        assert_eq!(total_frames_for(1.0, 30.0, &[]), 30);
    }

    #[test]
    fn timeline_marks_inclusive_frames() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("x_audio.json");
        let diarization = vec![DiarizationSegment {
            speaker: "SPEAKER_00".into(),
            start: 0.0,
            end: 0.08,
        }];
        write_audio_json(&output, "x.mp4", &diarization, 0.12, 25.0, &test_logger()).unwrap();
        let value: Value = serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap();
        let frames = value["frames_analysis"].as_array().unwrap();
        assert_eq!(frames.len(), 3);
        assert_eq!(
            frames[0]["audio_info"]["active_speaker_labels"],
            json!(["SPEAKER_00"])
        );
        assert_eq!(
            frames[1]["audio_info"]["active_speaker_labels"],
            json!(["SPEAKER_00"])
        );
        assert_eq!(frames[2]["audio_info"]["active_speaker_labels"], json!([]));
    }

    #[test]
    fn round_to_uses_python_like_rounding() {
        assert_eq!(round_to(0.125, 2), 0.12);
        assert_eq!(round_to(0.135, 2), 0.14);
        assert_eq!(round_to(196.84 * 25.0, 0), 4921.0);
    }

    #[test]
    fn speaker_percentage_matches_python_half_values() {
        let diarization = vec![
            DiarizationSegment {
                speaker: "SPEAKER_00".into(),
                start: 0.0,
                end: 1.8,
            },
            DiarizationSegment {
                speaker: "SPEAKER_01".into(),
                start: 1.8,
                end: 3600.0,
            },
        ];
        let stats = speaker_stats(&diarization);
        assert_eq!(stats["SPEAKER_00"]["percentage"], json!(0.1));

        let diarization = vec![
            DiarizationSegment {
                speaker: "SPEAKER_00".into(),
                start: 0.0,
                end: 5.4,
            },
            DiarizationSegment {
                speaker: "SPEAKER_01".into(),
                start: 5.4,
                end: 3600.0,
            },
        ];
        let stats = speaker_stats(&diarization);
        assert_eq!(stats["SPEAKER_00"]["percentage"], json!(0.1));
    }

    #[test]
    fn segment_extraction_pads_silence() {
        let samples = vec![100_i16; 10];
        let segment = extract_segment(&samples, 5);
        assert_eq!(segment.len(), ECAPA_SEGMENT_SAMPLES);
        assert_eq!(segment[0], 0);
    }

    #[test]
    fn nearest_index_prefers_left_on_tie() {
        let all = [10, 20, 30];
        let selected = [10, 30];
        assert_eq!(nearest_indices(&all, &selected), vec![0, 0, 1]);
    }

    #[test]
    fn yamnet_progress_emits_at_interval_and_completion() {
        // Given: un logger STEP3 écrivant dans un dossier temporaire
        let dir = tempfile::tempdir().unwrap();
        let logger = Step3Logger::new(Some(dir.path())).unwrap();
        let video = Path::new("/tmp/clip.mp4");

        // When: des jalons intermédiaires, de pas 50 et final sont émis
        emit_yamnet_progress(0, 0, video, &logger);
        emit_yamnet_progress(1, 120, video, &logger);
        emit_yamnet_progress(50, 120, video, &logger);
        emit_yamnet_progress(120, 120, video, &logger);
        drop(logger);

        // Then: seuls les multiples de 50 et le total final figurent au journal
        let log_path = std::fs::read_dir(dir.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let content = std::fs::read_to_string(log_path).unwrap();
        assert!(!content.contains("1/120 patches"));
        assert!(content.contains("YAMNET_PROGRESS: 50/120 patches (41%) - clip.mp4"));
        assert!(content.contains("YAMNET_PROGRESS: 120/120 patches (100%) - clip.mp4"));
    }

    #[test]
    fn non_default_fps_drives_timeline_and_header() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("x_audio.json");
        let diarization = vec![DiarizationSegment {
            speaker: "SPEAKER_00".into(),
            start: 0.0,
            end: 0.2,
        }];
        write_audio_json(&output, "x.mp4", &diarization, 0.5, 30.0, &test_logger()).unwrap();
        let value: Value = serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap();
        assert_eq!(value["fps"], json!(30.0));
        assert_eq!(value["total_frames"], json!(15));
        let frames = value["frames_analysis"].as_array().unwrap();
        assert_eq!(frames.len(), 15);
        assert_eq!(
            frames[0]["audio_info"]["active_speaker_labels"],
            json!(["SPEAKER_00"])
        );
        assert_eq!(frames[0]["audio_info"]["timecode_sec"], json!(0.0));
        assert_eq!(frames[1]["audio_info"]["timecode_sec"], json!(0.033));
    }

    #[cfg(unix)]
    #[test]
    fn probe_reads_audio_fps_and_duration_in_a_single_call() {
        let dir = tempfile::tempdir().unwrap();
        let counter = dir.path().join("ffprobe.count");
        let ffprobe = dir.path().join("ffprobe");
        let script = format!(
            r#"#!/bin/sh
printf '1\n' >> '{}'
printf '%s' '{{"streams":[{{"codec_type":"audio","r_frame_rate":"0/0"}},{{"codec_type":"video","r_frame_rate":"30000/1001"}}],"format":{{"duration":"12.500000"}}}}'
"#,
            counter.display()
        );
        crate::test_support::write_executable(&ffprobe, &script);
        let probe = probe_audio_media(Path::new("clip.mp4"), &ffprobe).unwrap();
        assert!(probe.has_audio);
        assert!((probe.fps - 30000.0 / 1001.0).abs() < 1e-9);
        assert_eq!(probe.duration, Some(12.5));
        let calls = std::fs::read_to_string(&counter).unwrap();
        assert_eq!(calls.lines().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn probe_detects_missing_audio_stream() {
        let dir = tempfile::tempdir().unwrap();
        let ffprobe = dir.path().join("ffprobe");
        crate::test_support::write_executable(
            &ffprobe,
            r#"#!/bin/sh
printf '%s' '{"streams":[{"codec_type":"video","r_frame_rate":"25/1"}],"format":{"duration":"4.0"}}'
"#,
        );
        let probe = probe_audio_media(Path::new("clip.mp4"), &ffprobe).unwrap();
        assert!(!probe.has_audio);
        assert_eq!(probe.fps, 25.0);
        assert_eq!(probe.duration, Some(4.0));
    }

    #[cfg(unix)]
    #[test]
    fn extract_audio_streams_pcm_and_probes_once() {
        let dir = tempfile::tempdir().unwrap();
        let counter = dir.path().join("ffprobe.count");
        let ffprobe = dir.path().join("ffprobe");
        let script = format!(
            r#"#!/bin/sh
printf '1\n' >> '{}'
printf '%s' '{{"streams":[{{"codec_type":"audio"}},{{"codec_type":"video","r_frame_rate":"30/1"}}],"format":{{"duration":"0.5"}}}}'
"#,
            counter.display()
        );
        crate::test_support::write_executable(&ffprobe, &script);
        let ffmpeg = dir.path().join("ffmpeg");
        crate::test_support::write_executable(
            &ffmpeg,
            r#"#!/usr/bin/env bash
printf '\x00\x00\xff\x7f\x01\x80\x02\x00'
"#,
        );
        let mut options = base_options(dir.path());
        options.ffprobe = ffprobe;
        options.ffmpeg = ffmpeg;
        let audio = extract_audio(Path::new("clip.mp4"), &options)
            .unwrap()
            .unwrap();
        assert_eq!(audio.samples, vec![0, 32767, -32767, 2]);
        assert_eq!(audio.fps, 30.0);
        assert_eq!(audio.duration, 0.5);
        let calls = std::fs::read_to_string(&counter).unwrap();
        assert_eq!(calls.lines().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn extract_audio_reports_ffmpeg_stderr() {
        let dir = tempfile::tempdir().unwrap();
        let ffprobe = dir.path().join("ffprobe");
        crate::test_support::write_executable(
            &ffprobe,
            r#"#!/bin/sh
printf '%s' '{"streams":[{"codec_type":"audio"}],"format":{"duration":"1.0"}}'
"#,
        );
        let ffmpeg = dir.path().join("ffmpeg");
        crate::test_support::write_executable(
            &ffmpeg,
            r#"#!/bin/sh
echo "decodeur en panne" >&2
exit 1
"#,
        );
        let mut options = base_options(dir.path());
        options.ffprobe = ffprobe;
        options.ffmpeg = ffmpeg;
        let error = extract_audio(Path::new("clip.mp4"), &options).unwrap_err();
        assert!(format!("{error:#}").contains("decodeur en panne"));
    }

    fn base_options(input_dir: &Path) -> Step3Options {
        Step3Options {
            input_dir: input_dir.to_path_buf(),
            force: false,
            device: Step3Device::Cpu,
            require_edgetpu: false,
            yamnet_split: true,
            yamnet: PathBuf::new(),
            yamnet_fallback: PathBuf::new(),
            mel_matrix: PathBuf::new(),
            ecapa: PathBuf::new(),
            tflite: PathBuf::new(),
            edgetpu: PathBuf::new(),
            onnxruntime: None,
            ffmpeg: PathBuf::from("ffmpeg"),
            ffprobe: PathBuf::from("ffprobe"),
            ffmpeg_threads: 0,
            cpu_threads: 1,
            vad_threshold: 0.2,
            hop_overlap: 0.5,
            median_filter_size: 5,
            hangover_sec: 1.0,
            embedding_stride: 1,
            adaptive_stride: false,
            adaptive_threshold: 100,
            clustering_threshold: 0.32,
            min_speaker_speech_duration: 7.0,
            ecapa_batch_size: 32,
            lock_path: None,
            logs_dir: None,
            skip_preserved_mov: true,
            preserved_mov_names: vec!["m6+.mov".into()],
            bypass: template::Bypass::default(),
        }
    }

    fn test_logger() -> Step3Logger {
        Step3Logger { file: None }
    }
}
