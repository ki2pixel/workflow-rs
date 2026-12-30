//! Normalisation vidéo STEP1 : MP4 / H.264 / progressif / 1920x1080 / cadence cible.
//!
//! Reproduit `utils/media_normalizer.py` : analyse ffprobe (fps réel, codec,
//! résolution, entrelacement), décision de conformité, encodage GPU avec repli
//! CPU et protection des `.mov` préservés. Les sources hors 1920x1080 sont
//! redimensionnées dans la même passe d'encodage (profil unique du pipeline).

use super::{RunLogger, Step1Options};
use crate::step2::is_preserved_media_with;
use rayon::prelude::*;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

const FPS_TOLERANCE: f64 = 0.1;
const TARGET_WIDTH: u32 = 1920;
const TARGET_HEIGHT: u32 = 1080;
const VIDEO_EXTENSIONS: [&str; 7] = ["mp4", "mov", "avi", "mkv", "webm", "flv", "wmv"];
const DEINTERLACE_FILTER: &str = "yadif";
const INTERLACE_PROBE_SECONDS: u32 = 1;
const AUDIO_COPY_CODECS: [&str; 3] = ["aac", "mp3", "ac3"];
const SKIP_NAME_TOKENS: [&str; 4] = [
    "_temp_conversion",
    "_converted",
    ".temp_compress",
    ".temp_normalize",
];
const MAX_PROBE_WORKERS: usize = 10;

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NormalizeOutcome {
    Success,
    /// L'encodage GPU a échoué avant publication : un essai CPU est utile.
    GpuFailed,
    /// Échec non réessayable (collision de nom, I/O, source invalide...).
    Failed,
}

impl NormalizeOutcome {
    fn is_success(self) -> bool {
        matches!(self, Self::Success)
    }
}

#[derive(Debug, Clone)]
pub struct VideoInfo {
    pub path: PathBuf,
    pub fps: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub interlaced: Option<bool>,
    pub error: Option<String>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct NormalizationSummary {
    pub total: usize,
    pub success: usize,
    pub failed: usize,
    pub skipped: usize,
}

impl NormalizationSummary {
    pub fn is_success(&self) -> bool {
        self.failed == 0
    }
}

pub fn parse_ffprobe_fraction(value: &str) -> Option<f64> {
    let value = value.trim();
    if value.is_empty() || value == "0/0" {
        return None;
    }
    if let Some((numerator, denominator)) = value.split_once('/') {
        let numerator = numerator.trim().parse::<f64>().ok()?;
        let denominator = denominator.trim().parse::<f64>().ok()?;
        if denominator == 0.0 {
            return None;
        }
        Some(numerator / denominator)
    } else {
        value.parse::<f64>().ok()
    }
}

fn first_video_stream(payload: &Value) -> Option<&Value> {
    payload
        .get("streams")?
        .as_array()?
        .iter()
        .find(|stream| stream.get("codec_type").and_then(Value::as_str) == Some("video"))
}

fn parse_positive_u32(value: Option<&Value>) -> Option<u32> {
    let value = value?;
    let raw = value
        .as_u64()
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))?;
    let parsed = u32::try_from(raw).ok()?;
    (parsed > 0).then_some(parsed)
}

pub fn parse_ffprobe_resolution(payload: &Value) -> Option<(u32, u32)> {
    let video = first_video_stream(payload)?;
    let width = parse_positive_u32(video.get("width"))?;
    let height = parse_positive_u32(video.get("height"))?;
    Some((width, height))
}

pub fn parse_ffprobe_fps(payload: &Value) -> Option<f64> {
    let video = first_video_stream(payload)?;

    let avg_fps = video
        .get("avg_frame_rate")
        .and_then(Value::as_str)
        .and_then(parse_ffprobe_fraction);
    let r_fps = video
        .get("r_frame_rate")
        .and_then(Value::as_str)
        .and_then(parse_ffprobe_fraction);

    let nb_frames = video
        .get("nb_frames")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty() && *value != "N/A")
        .and_then(|value| value.parse::<f64>().ok());
    let duration = video
        .get("duration")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty() && *value != "N/A")
        .and_then(|value| value.parse::<f64>().ok());

    let fps_from_counts = match (nb_frames, duration) {
        (Some(frames), Some(duration)) if frames > 0.0 && duration > 0.0 => Some(frames / duration),
        _ => None,
    };

    [fps_from_counts, avg_fps, r_fps]
        .into_iter()
        .flatten()
        .find(|candidate| *candidate > 0.0 && *candidate <= 240.0)
}

pub fn analyze_video(video_path: &Path, ffprobe: &Path) -> VideoInfo {
    let output = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height,avg_frame_rate,r_frame_rate,nb_frames,duration",
            "-of",
            "json",
        ])
        .arg(video_path)
        .output();

    let output = match output {
        Ok(output) if output.status.success() => output,
        Ok(output) => {
            return VideoInfo {
                path: video_path.to_path_buf(),
                fps: None,
                width: None,
                height: None,
                video_codec: None,
                audio_codec: None,
                interlaced: None,
                error: Some(format!(
                    "ffprobe a échoué: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )),
            };
        }
        Err(error) => {
            return VideoInfo {
                path: video_path.to_path_buf(),
                fps: None,
                width: None,
                height: None,
                video_codec: None,
                audio_codec: None,
                interlaced: None,
                error: Some(format!("ffprobe indisponible: {error}")),
            };
        }
    };

    let payload: Value = match serde_json::from_slice(&output.stdout) {
        Ok(payload) => payload,
        Err(error) => {
            return VideoInfo {
                path: video_path.to_path_buf(),
                fps: None,
                width: None,
                height: None,
                video_codec: None,
                audio_codec: None,
                interlaced: None,
                error: Some(format!("JSON ffprobe invalide: {error}")),
            };
        }
    };

    let fps = parse_ffprobe_fps(&payload);
    let resolution = parse_ffprobe_resolution(&payload);
    let mut video_codec = None;
    let mut audio_codec = None;
    if let Some(streams) = payload.get("streams").and_then(Value::as_array) {
        for stream in streams {
            match stream.get("codec_type").and_then(Value::as_str) {
                Some("video") if video_codec.is_none() => {
                    video_codec = stream
                        .get("codec_name")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
                Some("audio") if audio_codec.is_none() => {
                    audio_codec = stream
                        .get("codec_name")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
                _ => {}
            }
        }
    }

    let Some((width, height)) = resolution else {
        return VideoInfo {
            path: video_path.to_path_buf(),
            fps,
            width: None,
            height: None,
            video_codec,
            audio_codec,
            interlaced: None,
            error: Some("résolution vidéo introuvable dans la sortie ffprobe".into()),
        };
    };

    let interlaced = probe_interlaced(video_path, ffprobe);
    VideoInfo {
        path: video_path.to_path_buf(),
        fps,
        width: Some(width),
        height: Some(height),
        video_codec,
        audio_codec,
        interlaced,
        error: None,
    }
}

pub fn probe_interlaced(video_path: &Path, ffprobe: &Path) -> Option<bool> {
    let output = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-read_intervals",
            &format!("%+{INTERLACE_PROBE_SECONDS}"),
            "-show_entries",
            "frame=interlaced_frame",
            "-of",
            "csv=p=0",
        ])
        .arg(video_path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut flags = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.split(',').next().unwrap_or_default().trim());
    let mut has_flag = false;
    for flag in flags.by_ref() {
        has_flag = true;
        if flag == "1" {
            return Some(true);
        }
    }
    has_flag.then_some(false)
}

pub fn is_conformant(info: &VideoInfo, target_fps: f64) -> bool {
    if info.error.is_some() {
        return false;
    }
    if info
        .path
        .extension()
        .and_then(|value| value.to_str())
        .is_none_or(|value| !value.eq_ignore_ascii_case("mp4"))
    {
        return false;
    }
    if info
        .video_codec
        .as_deref()
        .is_none_or(|codec| !codec.eq_ignore_ascii_case("h264"))
    {
        return false;
    }
    if info.width != Some(TARGET_WIDTH) || info.height != Some(TARGET_HEIGHT) {
        return false;
    }
    let Some(fps) = info.fps else {
        return false;
    };
    if info.interlaced == Some(true) {
        return false;
    }
    (fps - target_fps).abs() <= FPS_TOLERANCE
}

fn resize_filter(info: &VideoInfo) -> Option<String> {
    let (Some(width), Some(height)) = (info.width, info.height) else {
        return None;
    };
    if width == TARGET_WIDTH && height == TARGET_HEIGHT {
        return None;
    }
    Some(format!(
        "scale={TARGET_WIDTH}:{TARGET_HEIGHT}:flags=lanczos"
    ))
}

fn build_filters(info: &VideoInfo, options: &Step1Options) -> Vec<String> {
    let mut filters = Vec::new();
    if info.interlaced == Some(true) {
        filters.push(DEINTERLACE_FILTER.to_string());
    }
    let needs_fps_fix = info
        .fps
        .is_some_and(|fps| (fps - options.fps).abs() > FPS_TOLERANCE);
    if needs_fps_fix {
        filters.push(format!("fps={}", options.fps));
    }
    if let Some(scale) = resize_filter(info) {
        filters.push(scale);
    }
    filters
}

fn downstream_artifacts(video_path: &Path) -> Vec<PathBuf> {
    let Some(stem) = video_path.file_stem().and_then(|value| value.to_str()) else {
        return Vec::new();
    };
    let directory = video_path.parent().unwrap_or_else(|| Path::new(""));
    [
        format!("{stem}.csv"),
        format!("{stem}_audio.json"),
        format!("{stem}.json"),
        format!("{stem}_tracking.json"),
        format!("{stem}_ae.json"),
        format!("{stem}_9x16.ecproj"),
        format!("{stem}_9x16_assist.ecproj"),
        format!("{stem}_mission.json"),
    ]
    .into_iter()
    .map(|name| directory.join(name))
    .filter(|path| path.is_file())
    .collect()
}

pub fn discover_videos(root: &Path, options: &Step1Options) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut candidates = Vec::new();
    let mut preserved = Vec::new();
    for entry in walkdir::WalkDir::new(root).follow_links(false) {
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy();
        if SKIP_NAME_TOKENS
            .iter()
            .any(|token| file_name.contains(token))
        {
            continue;
        }
        let extension = entry
            .path()
            .extension()
            .and_then(|value| value.to_str())
            .map(str::to_ascii_lowercase);
        if !extension
            .as_deref()
            .is_some_and(|extension| VIDEO_EXTENSIONS.contains(&extension))
        {
            continue;
        }
        let path = entry.path().to_path_buf();
        if is_preserved_media_with(
            &path,
            options.skip_preserved_mov,
            &options.preserved_mov_names,
            &options.ffprobe,
        ) {
            preserved.push(path);
        } else {
            candidates.push(path);
        }
    }
    candidates.sort();
    preserved.sort();
    (candidates, preserved)
}

pub fn normalize_video(
    info: &VideoInfo,
    options: &Step1Options,
    use_gpu: bool,
    logger: &RunLogger,
) -> bool {
    normalize_video_inner(info, options, use_gpu, logger).is_success()
}

fn normalize_video_inner(
    info: &VideoInfo,
    options: &Step1Options,
    use_gpu: bool,
    logger: &RunLogger,
) -> NormalizeOutcome {
    let video_path = &info.path;
    if let Some(error) = &info.error {
        logger.line(format!(
            "Normalisation impossible pour {}: {error}",
            video_path.display()
        ));
        return NormalizeOutcome::Failed;
    }
    if is_preserved_media_with(
        video_path,
        options.skip_preserved_mov,
        &options.preserved_mov_names,
        &options.ffprobe,
    ) {
        logger.line(format!(
            "Média .mov préservé ignoré par le worker: {}",
            video_path.display()
        ));
        return NormalizeOutcome::Success;
    }

    let interlaced = info.interlaced == Some(true);
    let use_gpu = use_gpu && !interlaced;
    let worker_type = if use_gpu { "GPU" } else { "CPU" };
    let final_destination = video_path.with_extension("mp4");
    if final_destination != *video_path && final_destination.exists() {
        logger.line(format!(
            "Collision de nom pour {} : {} existe déjà, aucun écrasement (fichier laissé en échec).",
            video_path.display(),
            final_destination.display()
        ));
        return NormalizeOutcome::Failed;
    }
    let temp_output_path = temp_output_path(video_path);

    let fps_label = info
        .fps
        .map(|fps| format!("{fps:.2}"))
        .unwrap_or_else(|| "Inconnu".into());
    logger.line(format!(
        "Normalisation ({worker_type}) démarrée pour {} (FPS={fps_label}, Audio={}{})",
        video_path.display(),
        info.audio_codec.as_deref().unwrap_or("None"),
        if interlaced {
            ", désentrelacement"
        } else {
            ""
        }
    ));

    if let Some(scale) = resize_filter(info) {
        let source_width = info.width.unwrap_or(0);
        let source_height = info.height.unwrap_or(0);
        logger.line(format!(
            "Redimensionnement 1920x1080 requis pour {} : {}x{} → {}x{} (filtre {scale})",
            video_path.display(),
            source_width,
            source_height,
            TARGET_WIDTH,
            TARGET_HEIGHT
        ));
        let artifacts = downstream_artifacts(video_path);
        if !artifacts.is_empty() {
            let names = artifacts
                .iter()
                .filter_map(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(", ");
            logger.line(format!(
                "AVERTISSEMENT STEP1: {} artefact(s) aval existant(s) pour {} ({names}) ; ils seront obsolètes après redimensionnement, relancer STEP2 à STEP8.",
                artifacts.len(),
                video_path.display()
            ));
        }
    }

    let filters = build_filters(info, options);
    let mut command = Command::new(&options.ffmpeg);
    command.args(["-nostdin", "-y", "-hide_banner"]);
    if use_gpu {
        command.args(["-hwaccel", "cuda"]);
    }
    command.arg("-i").arg(video_path);
    if !filters.is_empty() {
        command.arg("-vf").arg(filters.join(","));
    }
    if use_gpu {
        command.args([
            "-c:v",
            "h264_nvenc",
            "-preset",
            "p5",
            "-tune",
            "hq",
            "-cq",
            &options.crf.to_string(),
            "-pix_fmt",
            "yuv420p",
        ]);
    } else {
        command.args([
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            &options.crf.to_string(),
            "-pix_fmt",
            "yuv420p",
        ]);
    }
    if info
        .audio_codec
        .as_deref()
        .is_some_and(|codec| AUDIO_COPY_CODECS.contains(&codec.to_ascii_lowercase().as_str()))
    {
        command.args(["-c:a", "copy"]);
    } else {
        command.args(["-c:a", "aac", "-b:a", "192k"]);
    }
    command.arg(&temp_output_path);

    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let result = command.spawn().and_then(|child| {
        let _guard = crate::process::ChildGuard::register(child.id());
        child.wait_with_output()
    });
    match result {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            logger.line(format!(
                "Erreur FFmpeg ({worker_type}) pour {}.\nStderr: {}",
                video_path.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
            remove_if_exists(&temp_output_path);
            return if use_gpu {
                NormalizeOutcome::GpuFailed
            } else {
                NormalizeOutcome::Failed
            };
        }
        Err(error) => {
            logger.line(format!(
                "Erreur FFmpeg ({worker_type}) pour {}: {error}",
                video_path.display()
            ));
            remove_if_exists(&temp_output_path);
            return NormalizeOutcome::Failed;
        }
    }

    if final_destination != *video_path && final_destination.exists() {
        logger.line(format!(
            "Collision de nom pour {} : {} existe déjà, aucun écrasement (fichier laissé en échec).",
            video_path.display(),
            final_destination.display()
        ));
        remove_if_exists(&temp_output_path);
        return NormalizeOutcome::Failed;
    }
    if let Err(error) = commit_normalized_output(video_path, &temp_output_path, &final_destination)
    {
        logger.line(format!(
            "Publication impossible de {} vers {}: {error}",
            temp_output_path.display(),
            final_destination.display()
        ));
        remove_if_exists(&temp_output_path);
        return NormalizeOutcome::Failed;
    }
    logger.line(format!(
        "Succès ({worker_type}): {} normalisée (MP4/H.264/{}x{}/{:.1} fps).",
        video_path.display(),
        TARGET_WIDTH,
        TARGET_HEIGHT,
        options.fps
    ));
    NormalizeOutcome::Success
}

pub fn normalize_video_with_fallback(
    info: &VideoInfo,
    options: &Step1Options,
    logger: &RunLogger,
) -> bool {
    if !options.use_gpu {
        return normalize_video(info, options, false, logger);
    }
    match normalize_video_inner(info, options, true, logger) {
        NormalizeOutcome::Success => true,
        NormalizeOutcome::Failed => false,
        NormalizeOutcome::GpuFailed => {
            logger.line(format!(
                "Fallback CPU déclenché pour {}",
                info.path.display()
            ));
            normalize_video(info, options, false, logger)
        }
    }
}

pub fn normalize_videos_in(
    root: &Path,
    options: &Step1Options,
    logger: &RunLogger,
) -> NormalizationSummary {
    logger.line(format!(
        "Recherche de vidéos ({}) dans {}...",
        VIDEO_EXTENSIONS
            .iter()
            .map(|extension| format!(".{extension}"))
            .collect::<Vec<_>>()
            .join(", "),
        root.display()
    ));

    let (candidates, preserved) = discover_videos(root, options);
    for logo in &preserved {
        logger.line(format!(
            "--- Média .mov préservé (non normalisé, alpha/liste noire): {} ---",
            logo.display()
        ));
    }
    if !preserved.is_empty() {
        logger.line(format!(
            "{} média(s) .mov préservé(s) ignoré(s) par la normalisation (alpha conservé jusqu'à la finalisation).",
            preserved.len()
        ));
    }

    let analyzed = analyze_many(&candidates, options);
    let analysis_failure_count = analyzed.iter().filter(|info| info.error.is_some()).count();
    for info in analyzed.iter().filter(|info| info.error.is_some()) {
        logger.line(format!(
            "Analyse impossible, fichier laissé en l'état: {} ({})",
            info.path.display(),
            info.error.as_deref().unwrap_or_default()
        ));
    }

    let mut usable: Vec<VideoInfo> = analyzed
        .into_iter()
        .filter(|info| info.error.is_none())
        .collect();
    let mut conformant = Vec::new();
    if !options.force_normalize {
        let (skipped, remaining): (Vec<VideoInfo>, Vec<VideoInfo>) = usable
            .into_iter()
            .partition(|info| is_conformant(info, options.fps));
        conformant = skipped;
        usable = remaining;
        for info in &conformant {
            logger.line(format!("Déjà conforme, ignorée: {}", info.path.display()));
        }
    }

    let total = usable.len();
    let skipped = conformant.len() + preserved.len();
    logger.line(format!("TOTAL_VIDEOS_TO_PROCESS: {total}"));

    if total == 0 {
        logger.line("Aucune vidéo à normaliser.");
        return NormalizationSummary {
            total: 0,
            success: 0,
            failed: analysis_failure_count,
            skipped,
        };
    }

    logger.line(format!(
        "Lancement du pool de normalisation ({} workers max) pour {} vidéo(s).",
        options.gpu_workers, total
    ));

    let completed = AtomicUsize::new(0);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(options.gpu_workers.max(1))
        .build();
    let process = |info: &VideoInfo| {
        let index = completed.fetch_add(1, Ordering::SeqCst) + 1;
        let percent = index * 100 / total;
        logger.line(format!(
            "--- Normalisation ({index}/{total}): {} ---",
            info.path.display()
        ));
        logger.line(format!(
            "INTERNAL_PROGRESS: {index}/{total} vidéos ({percent}%) - {}",
            info.path.display()
        ));
        normalize_video_with_fallback(info, options, logger)
    };

    let success_count = match pool {
        Ok(pool) => pool.install(|| usable.par_iter().filter(|info| process(info)).count()),
        Err(_) => usable.iter().filter(|info| process(info)).count(),
    };

    let failures = analysis_failure_count + (total - success_count);
    logger.line(format!(
        "--- Normalisation terminée : {success_count}/{total} réussie(s) ---"
    ));
    NormalizationSummary {
        total,
        success: success_count,
        failed: failures,
        skipped,
    }
}

fn analyze_many(paths: &[PathBuf], options: &Step1Options) -> Vec<VideoInfo> {
    if paths.is_empty() {
        return Vec::new();
    }
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(options.probe_workers.clamp(1, MAX_PROBE_WORKERS))
        .build();
    match pool {
        Ok(pool) => pool.install(|| {
            paths
                .par_iter()
                .map(|path| analyze_video(path, &options.ffprobe))
                .collect()
        }),
        Err(_) => paths
            .iter()
            .map(|path| analyze_video(path, &options.ffprobe))
            .collect(),
    }
}

fn temp_output_path(path: &Path) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "video".into());
    let extension = path
        .extension()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "source".into());
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(
        "{stem}.{extension}.temp_normalize.{}.{sequence}.mp4",
        std::process::id()
    ))
}

fn remove_if_exists(path: &Path) {
    if path.exists() {
        let _ = fs::remove_file(path);
    }
}

fn commit_normalized_output(
    source: &Path,
    temp_output_path: &Path,
    final_destination: &Path,
) -> io::Result<()> {
    move_file(temp_output_path, final_destination)?;
    if final_destination != source {
        match fs::remove_file(source) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn move_file(source: &Path, destination: &Path) -> io::Result<()> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(source, destination)?;
            fs::remove_file(source)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fps_prefers_counted_frames() {
        let payload = json!({
            "streams": [{
                "codec_type": "video",
                "avg_frame_rate": "25/1",
                "r_frame_rate": "25/1",
                "nb_frames": "2318",
                "duration": "182.20"
            }]
        });
        let fps = parse_ffprobe_fps(&payload).unwrap();
        assert!(fps > 12.6 && fps < 12.8);
    }

    #[test]
    fn fps_falls_back_to_average_rate() {
        let payload = json!({
            "streams": [{
                "codec_type": "video",
                "avg_frame_rate": "25/1",
                "r_frame_rate": "50/1"
            }]
        });
        assert_eq!(parse_ffprobe_fps(&payload), Some(25.0));
    }

    #[test]
    fn invalid_fractions_are_rejected() {
        assert_eq!(parse_ffprobe_fraction(""), None);
        assert_eq!(parse_ffprobe_fraction("0/0"), None);
        assert_eq!(parse_ffprobe_fraction("25/0"), None);
        assert_eq!(parse_ffprobe_fraction("25/2"), Some(12.5));
    }

    #[test]
    fn resolution_is_parsed_from_first_video_stream() {
        let payload = json!({
            "streams": [
                {"codec_type": "audio", "width": 1, "height": 2},
                {"codec_type": "video", "width": 3840, "height": 2160},
                {"codec_type": "video", "width": 1920, "height": 1080}
            ]
        });
        assert_eq!(parse_ffprobe_resolution(&payload), Some((3840, 2160)));
    }

    #[test]
    fn resolution_rejects_missing_or_zero_dimensions() {
        assert_eq!(parse_ffprobe_resolution(&json!({"streams": []})), None);
        assert_eq!(
            parse_ffprobe_resolution(&json!({
                "streams": [{"codec_type": "video", "width": 3840}]
            })),
            None
        );
        assert_eq!(
            parse_ffprobe_resolution(&json!({
                "streams": [{"codec_type": "video", "width": 0, "height": 2160}]
            })),
            None
        );
        assert_eq!(
            parse_ffprobe_resolution(&json!({
                "streams": [{"codec_type": "video", "width": "1280", "height": "720"}]
            })),
            Some((1280, 720))
        );
    }

    fn info_with_resolution(
        path: &str,
        fps: f64,
        codec: &str,
        interlaced: bool,
        resolution: Option<(u32, u32)>,
    ) -> VideoInfo {
        let (width, height) = resolution.map_or((None, None), |(w, h)| (Some(w), Some(h)));
        VideoInfo {
            path: PathBuf::from(path),
            fps: Some(fps),
            width,
            height,
            video_codec: Some(codec.into()),
            audio_codec: None,
            interlaced: Some(interlaced),
            error: None,
        }
    }

    fn info(path: &str, fps: f64, codec: &str, interlaced: bool) -> VideoInfo {
        info_with_resolution(path, fps, codec, interlaced, Some((1920, 1080)))
    }

    #[test]
    fn conformance_requires_mp4_h264_target_fps_and_resolution() {
        assert!(is_conformant(&info("clip.mp4", 25.0, "h264", false), 25.0));
        assert!(!is_conformant(&info("clip.mkv", 25.0, "h264", false), 25.0));
        assert!(!is_conformant(
            &info("clip.mp4", 25.0, "mpeg4", false),
            25.0
        ));
        assert!(!is_conformant(&info("clip.mp4", 30.0, "h264", false), 25.0));
        assert!(!is_conformant(&info("clip.mp4", 25.0, "h264", true), 25.0));
        assert!(!is_conformant(
            &info_with_resolution("clip.mp4", 25.0, "h264", false, Some((3840, 2160))),
            25.0
        ));
        assert!(!is_conformant(
            &info_with_resolution("clip.mp4", 25.0, "h264", false, Some((1280, 720))),
            25.0
        ));
        assert!(!is_conformant(
            &info_with_resolution("clip.mp4", 25.0, "h264", false, None),
            25.0
        ));
    }

    #[test]
    fn conformance_rejects_unknown_fps_and_errors() {
        let mut unknown = info("clip.mp4", 25.0, "h264", false);
        unknown.fps = None;
        assert!(!is_conformant(&unknown, 25.0));
        let mut failed = info("clip.mp4", 25.0, "h264", false);
        failed.error = Some("boom".into());
        assert!(!is_conformant(&failed, 25.0));
    }

    #[test]
    fn filters_resize_sources_outside_1080p_and_keep_existing_order() {
        let temp = tempfile::tempdir().unwrap();
        let options = test_options(&temp, PathBuf::from("ffmpeg"));
        let hd = info("clip.mp4", 25.0, "h264", false);
        assert!(build_filters(&hd, &options).is_empty());

        let mut uhd = info("clip.uhd.mp4", 25.0, "h264", false);
        uhd.width = Some(3840);
        uhd.height = Some(2160);
        assert_eq!(
            build_filters(&uhd, &options),
            vec!["scale=1920:1080:flags=lanczos"]
        );

        let mut hd720 = info("clip.720.mp4", 25.0, "h264", false);
        hd720.width = Some(1280);
        hd720.height = Some(720);
        assert_eq!(
            build_filters(&hd720, &options),
            vec!["scale=1920:1080:flags=lanczos"]
        );

        let interlaced_4k =
            info_with_resolution("clip.1080i.mp4", 30.0, "h264", true, Some((3840, 2160)));
        assert_eq!(
            build_filters(&interlaced_4k, &options),
            vec!["yadif", "fps=25", "scale=1920:1080:flags=lanczos"]
        );
    }

    #[test]
    fn downstream_artifacts_are_detected() {
        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("clip.mp4");
        fs::write(&video, b"video").unwrap();
        fs::write(temp.path().join("clip.csv"), b"csv").unwrap();
        fs::write(temp.path().join("clip_tracking.json"), b"{}").unwrap();
        fs::write(temp.path().join("other_tracking.json"), b"{}").unwrap();
        let artifacts = downstream_artifacts(&video);
        let names: Vec<_> = artifacts
            .iter()
            .filter_map(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["clip.csv", "clip_tracking.json"]);
    }

    #[test]
    fn temp_output_path_is_unique_per_source_extension_and_call() {
        let avi = temp_output_path(Path::new("/tmp/clip.avi"));
        let mkv = temp_output_path(Path::new("/tmp/clip.mkv"));
        let avi_again = temp_output_path(Path::new("/tmp/clip.avi"));
        assert_ne!(avi, mkv);
        assert_ne!(avi, avi_again);
        let avi_name = avi.file_name().unwrap().to_string_lossy();
        assert!(avi_name.contains(".avi.temp_normalize."));
        assert!(avi_name.ends_with(".mp4"));
        assert_eq!(avi.parent(), Some(Path::new("/tmp")));
    }

    fn has_normalize_temp(dir: &Path) -> bool {
        fs::read_dir(dir).unwrap().flatten().any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .contains(".temp_normalize")
        })
    }

    #[test]
    fn commit_keeps_source_when_move_fails_and_deletes_it_after_success() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("clip.avi");
        let temp_output = temp.path().join("clip.temp_normalize.mp4");
        let destination = temp.path().join("clip.mp4");
        fs::write(&source, b"source").unwrap();
        fs::write(&temp_output, b"converted").unwrap();
        fs::create_dir(&destination).unwrap();
        assert!(commit_normalized_output(&source, &temp_output, &destination).is_err());
        assert_eq!(fs::read(&source).unwrap(), b"source");
        assert!(temp_output.exists());

        fs::remove_dir(&destination).unwrap();
        commit_normalized_output(&source, &temp_output, &destination).unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"converted");
        assert!(!source.exists());
        assert!(!temp_output.exists());
    }

    #[cfg(unix)]
    fn fake_ffmpeg(temp: &tempfile::TempDir, exit_code: u8) -> PathBuf {
        let path = temp.path().join("fake-ffmpeg");
        crate::test_support::write_executable(
            &path,
            &format!(
                "#!/bin/sh\nfor last; do :; done\nprintf converted > \"$last\"\nexit {exit_code}\n"
            ),
        );
        path
    }

    #[cfg(unix)]
    fn fake_ffmpeg_recording_args(temp: &tempfile::TempDir, args_file: &Path) -> PathBuf {
        let path = temp.path().join("fake-ffmpeg-recording");
        crate::test_support::write_executable(
            &path,
            &format!(
                "#!/bin/sh\nif [ -t 0 ]; then echo stdin-tty >&2; exit 2; fi\nif IFS= read -r _line; then echo unexpected-stdin >&2; exit 4; fi\nprintf '%s\\n' \"$@\" > '{}'\nfor last; do :; done\nprintf converted > \"$last\"\nexit 0\n",
                args_file.display()
            ),
        );
        path
    }

    fn test_options(temp: &tempfile::TempDir, ffmpeg: PathBuf) -> Step1Options {
        Step1Options {
            source_dir: temp.path().join("downloads"),
            projects_dir: temp.path().join("projects"),
            logs_dir: temp.path().join("logs"),
            keyword: "Camille".into(),
            docs_subfolder: "docs".into(),
            delete_archive: false,
            normalize: true,
            force_normalize: false,
            fps: 25.0,
            use_gpu: false,
            crf: 28,
            gpu_workers: 1,
            probe_workers: 1,
            ffmpeg,
            ffprobe: PathBuf::from("/nonexistent/ffprobe"),
            unrar: PathBuf::from("/nonexistent/unrar"),
            skip_preserved_mov: true,
            preserved_mov_names: vec!["m6+.mov".into()],
            log_file: None,
            lock_path: None,
            max_extracted_bytes: 100 * 1024 * 1024 * 1024,
            max_compression_ratio: 200,
        }
    }

    #[cfg(unix)]
    #[test]
    fn normalize_replaces_the_source_and_removes_the_temp_file() {
        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("clip.avi");
        fs::write(&video, b"source").unwrap();
        let options = test_options(&temp, fake_ffmpeg(&temp, 0));
        let info = info(video.to_str().unwrap(), 30.0, "mpeg4", false);
        let logger = RunLogger::new(None);
        assert!(normalize_video(&info, &options, false, &logger));
        assert!(temp.path().join("clip.mp4").exists());
        assert!(!video.exists());
        assert!(!has_normalize_temp(temp.path()));
    }

    #[cfg(unix)]
    #[test]
    fn normalize_never_overwrites_an_existing_mp4() {
        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("clip.avi");
        fs::write(&video, b"source").unwrap();
        fs::write(temp.path().join("clip.mp4"), b"precious").unwrap();
        let options = test_options(&temp, fake_ffmpeg(&temp, 0));
        let info = info(video.to_str().unwrap(), 30.0, "mpeg4", false);
        let logger = RunLogger::new(None);
        assert!(!normalize_video(&info, &options, false, &logger));
        assert_eq!(fs::read(temp.path().join("clip.mp4")).unwrap(), b"precious");
        assert!(video.exists());
        assert!(!has_normalize_temp(temp.path()));
    }

    #[cfg(unix)]
    #[test]
    fn ffmpeg_failure_removes_the_temp_file() {
        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("clip.avi");
        fs::write(&video, b"source").unwrap();
        let options = test_options(&temp, fake_ffmpeg(&temp, 1));
        let info = info(video.to_str().unwrap(), 30.0, "mpeg4", false);
        let logger = RunLogger::new(None);
        assert!(!normalize_video(&info, &options, false, &logger));
        assert!(video.exists());
        assert!(!has_normalize_temp(temp.path()));
    }

    #[cfg(unix)]
    #[test]
    fn normalize_applies_scale_filter_for_4k_and_720p_sources() {
        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("clip.mp4");
        fs::write(&video, b"source").unwrap();
        let args_file = temp.path().join("ffmpeg-args.txt");
        let options = test_options(&temp, fake_ffmpeg_recording_args(&temp, &args_file));
        let source = info_with_resolution(
            video.to_str().unwrap(),
            25.0,
            "h264",
            false,
            Some((3840, 2160)),
        );
        let logger = RunLogger::new(None);
        assert!(normalize_video(&source, &options, false, &logger));
        let args = fs::read_to_string(&args_file).unwrap();
        assert!(
            args.lines().any(|line| line == "-nostdin"),
            "arguments ffmpeg sans -nostdin: {args}"
        );
        assert!(
            args.lines()
                .any(|line| line == "scale=1920:1080:flags=lanczos"),
            "arguments ffmpeg: {args}"
        );
        assert!(temp.path().join("clip.mp4").exists());
        assert!(!has_normalize_temp(temp.path()));

        let low = info_with_resolution(
            video.to_str().unwrap(),
            25.0,
            "h264",
            false,
            Some((1280, 720)),
        );
        assert!(normalize_video(&low, &options, false, &logger));
        let args = fs::read_to_string(&args_file).unwrap();
        assert!(
            args.lines()
                .any(|line| line == "scale=1920:1080:flags=lanczos"),
            "arguments ffmpeg 720p: {args}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn normalize_1080p_force_keeps_filters_empty_and_does_not_rescale() {
        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("clip.mp4");
        fs::write(&video, b"source").unwrap();
        let args_file = temp.path().join("ffmpeg-args.txt");
        let options = test_options(&temp, fake_ffmpeg_recording_args(&temp, &args_file));
        let source = info(video.to_str().unwrap(), 25.0, "h264", false);
        let logger = RunLogger::new(None);
        assert!(normalize_video(&source, &options, false, &logger));
        let args = fs::read_to_string(&args_file).unwrap();
        assert!(!args.lines().any(|line| line == "-vf"), "arguments: {args}");
        assert!(
            !args.lines().any(|line| line.starts_with("scale=")),
            "arguments: {args}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn analyze_video_reads_resolution_and_reports_missing_dimensions() {
        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("clip.mp4");
        fs::write(&video, b"video").unwrap();
        let ffprobe = temp.path().join("ffprobe");
        crate::test_support::write_executable(
            &ffprobe,
            r#"#!/bin/sh
case "$*" in
  *interlaced_frame*) printf '0\n' ;;
  *) printf '%s' '{"streams":[{"codec_type":"video","codec_name":"h264","width":3840,"height":2160,"avg_frame_rate":"25/1","r_frame_rate":"25/1","nb_frames":"25","duration":"1.000000"}]}' ;;
esac
"#,
        );
        let parsed = analyze_video(&video, &ffprobe);
        assert_eq!(parsed.error, None);
        assert_eq!((parsed.width, parsed.height), (Some(3840), Some(2160)));
        assert_eq!(parsed.video_codec.as_deref(), Some("h264"));
        assert_eq!(parsed.interlaced, Some(false));

        let missing = temp.path().join("ffprobe-missing-resolution");
        crate::test_support::write_executable(
            &missing,
            r#"#!/bin/sh
case "$*" in
  *interlaced_frame*) printf '0\n' ;;
  *) printf '%s' '{"streams":[{"codec_type":"video","codec_name":"h264","avg_frame_rate":"25/1","r_frame_rate":"25/1","nb_frames":"25","duration":"1.000000"}]}' ;;
esac
"#,
        );
        let failed = analyze_video(&video, &missing);
        assert!(failed
            .error
            .as_deref()
            .is_some_and(|message| message.contains("résolution")));
    }

    #[test]
    fn discovery_separates_preserved_mov_and_skips_temp_artifacts() {
        let temp = tempfile::tempdir().unwrap();
        let docs = temp.path().join("docs");
        fs::create_dir_all(&docs).unwrap();
        fs::write(docs.join("ready.mp4"), b"video").unwrap();
        fs::write(docs.join("clip.avi"), b"video").unwrap();
        fs::write(docs.join("logo.mov"), b"video").unwrap();
        fs::write(docs.join("m6+.mov"), b"video").unwrap();
        fs::write(docs.join("clip.temp_normalize.mp4"), b"partial").unwrap();
        let options = test_options(&temp, PathBuf::from("ffmpeg"));
        let (candidates, preserved) = discover_videos(&docs, &options);
        let candidate_names: Vec<_> = candidates
            .iter()
            .filter_map(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        let preserved_names: Vec<_> = preserved
            .iter()
            .filter_map(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        assert_eq!(candidate_names, vec!["clip.avi", "ready.mp4"]);
        assert_eq!(preserved_names, vec!["logo.mov", "m6+.mov"]);
    }

    #[cfg(unix)]
    #[test]
    fn collision_does_not_trigger_cpu_fallback() {
        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("clip.avi");
        fs::write(&video, b"source").unwrap();
        fs::write(temp.path().join("clip.mp4"), b"precious").unwrap();
        let args_file = temp.path().join("ffmpeg-args.txt");
        let mut options = test_options(&temp, fake_ffmpeg_recording_args(&temp, &args_file));
        options.use_gpu = true;
        let info = info(video.to_str().unwrap(), 30.0, "mpeg4", false);
        let logger = RunLogger::new(None);
        assert!(!normalize_video_with_fallback(&info, &options, &logger));
        assert!(
            !args_file.exists(),
            "la collision doit être détectée avant tout encodage"
        );
        assert_eq!(fs::read(temp.path().join("clip.mp4")).unwrap(), b"precious");
        assert!(video.exists());
        assert!(!has_normalize_temp(temp.path()));
    }

    #[cfg(unix)]
    #[test]
    fn gpu_ffmpeg_failure_still_triggers_one_cpu_fallback() {
        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("clip.avi");
        fs::write(&video, b"source").unwrap();
        let args_file = temp.path().join("ffmpeg-args.txt");
        let ffmpeg = temp.path().join("fake-ffmpeg-gpu-fail");
        crate::test_support::write_executable(
            &ffmpeg,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\ncase \" $* \" in *\" h264_nvenc \"*) exit 1 ;; esac\nfor last; do :; done\nprintf converted > \"$last\"\nexit 0\n",
                args_file.display()
            ),
        );
        let mut options = test_options(&temp, ffmpeg);
        options.use_gpu = true;
        let info = info(video.to_str().unwrap(), 30.0, "mpeg4", false);
        let logger = RunLogger::new(None);
        assert!(normalize_video_with_fallback(&info, &options, &logger));
        let args = fs::read_to_string(&args_file).unwrap();
        assert_eq!(args.lines().filter(|line| *line == "h264_nvenc").count(), 1);
        assert_eq!(args.lines().filter(|line| *line == "libx264").count(), 1);
        assert!(temp.path().join("clip.mp4").exists());
        assert!(!video.exists());
        assert!(!has_normalize_temp(temp.path()));
    }
}
