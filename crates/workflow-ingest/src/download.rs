//! Téléchargement reprenable des archives Dropbox / R2.
//!
//! Reproduit `services/download_service.py` : sonde HEAD, fichier `.part`,
//! reprise HTTP `Range`, validation ZIP et erreurs typées.

use crate::error::IngestResult as Result;
use crate::url::{normalize_url, rewrite_dropbox_to_dl_host};
use futures_util::StreamExt;
use parking_lot::Mutex;
use regex::Regex;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{
    ACCEPT_ENCODING, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE,
};
use reqwest::{Client, StatusCode};
use serde::Serialize;
use std::collections::HashSet;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::fs::{self, File, OpenOptions};
use tokio::io::AsyncWriteExt;
use workflow_core::DownloadConfig;

pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    NotFound,
    Auth,
    HttpError,
    Network,
    Stalled,
    Incomplete,
    InvalidPayload,
    TooLarge,
    LocalIo,
    Internal,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::Auth => "auth",
            Self::HttpError => "http_error",
            Self::Network => "network",
            Self::Stalled => "stalled",
            Self::Incomplete => "incomplete",
            Self::InvalidPayload => "invalid_payload",
            Self::TooLarge => "too_large",
            Self::LocalIo => "local_io",
            Self::Internal => "internal",
        }
    }

    fn retryable(self) -> bool {
        !matches!(
            self,
            Self::NotFound
                | Self::Auth
                | Self::InvalidPayload
                | Self::TooLarge
                | Self::LocalIo
                | Self::Internal
        )
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadResult {
    pub success: bool,
    pub download_id: String,
    pub filename: String,
    pub filepath: Option<PathBuf>,
    pub size_bytes: u64,
    pub message: String,
    pub status: String,
    pub status_code: Option<u16>,
    pub error_kind: Option<ErrorKind>,
    pub bytes_downloaded: u64,
    pub attempts: u32,
    pub resumed_from: u64,
    pub url: Option<String>,
}

pub type ProgressCallback = Arc<dyn Fn(&str, u32, &str) + Send + Sync>;

#[derive(Debug, Clone, Default)]
struct ProbeResult {
    status_code: Option<u16>,
    content_type: String,
    content_disposition: String,
    content_length: Option<u64>,
    accept_ranges: bool,
}

struct StreamOutcome {
    ok: bool,
    status_code: Option<u16>,
    error_kind: Option<ErrorKind>,
    error_message: String,
    total_on_disk: u64,
    expected_total: Option<u64>,
    content_type: String,
    restart_required: bool,
}

pub struct Downloader {
    client: Client,
    config: DownloadConfig,
}

/// Résolveur qui refuse les cibles loopback, privées, link-local et
/// multicast. Il protège le téléchargeur contre une URL webhook compromise
/// (SSRF), y compris après redirection.
#[derive(Debug)]
struct PublicOnlyResolver;

impl Resolve for PublicOnlyResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let host = name.as_str().to_string();
            let resolved = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let addresses: Vec<SocketAddr> = resolved
                .filter(|address| is_public_ip(address.ip()))
                .collect();
            if addresses.is_empty() {
                let error: Box<dyn std::error::Error + Send + Sync> = Box::new(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("adresse non publique refusée pour {host}"),
                ));
                return Err(error);
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

fn is_public_ip(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_ipv4(address),
        IpAddr::V6(address) => {
            if let Some(mapped) = address.to_ipv4_mapped() {
                return is_public_ipv4(mapped);
            }
            !(address.is_loopback()
                || address.is_unspecified()
                || address.is_multicast()
                || address.is_unique_local()
                || address.is_unicast_link_local())
        }
    }
}

fn is_public_ipv4(address: Ipv4Addr) -> bool {
    let octets = address.octets();
    let cgnat = octets[0] == 100 && (octets[1] & 0xc0) == 64;
    !(address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_broadcast()
        || address.is_documentation()
        || address.is_unspecified()
        || address.is_multicast()
        || octets[0] == 0
        || cgnat)
}

/// Refuse une URL dont l'hôte est une IP littérale non publique.
///
/// `PublicOnlyResolver` ne voit que les noms de domaine : hyper se connecte
/// directement à une IP littérale sans passer par le résolveur DNS. Cette
/// validation couvre donc l'URL initiale et chaque cible de redirection.
fn validate_url_host(
    url: &reqwest::Url,
    allow_private: bool,
) -> std::result::Result<(), io::Error> {
    if allow_private {
        return Ok(());
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) if !is_public_ipv4(ip) => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("IP littérale non publique refusée: {ip}"),
        )),
        Some(url::Host::Ipv6(ip)) if !is_public_ip(IpAddr::V6(ip)) => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("IPv6 littérale non publique refusée: {ip}"),
        )),
        Some(_) => Ok(()),
        None => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "hôte absent de l'URL",
        )),
    }
}

fn validate_request_url(raw_url: &str, allow_private: bool) -> std::result::Result<(), io::Error> {
    let url = reqwest::Url::parse(raw_url).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("URL invalide: {error}"),
        )
    })?;
    validate_url_host(&url, allow_private)
}

/// Politique de redirection bornée qui réapplique le filtre anti-SSRF à
/// chaque saut. `previous()` inclut l'URL initiale : `> 3` autorise donc
/// exactement trois redirections, comme l'ancien `Policy::limited(3)`.
fn redirect_policy(allow_private: bool) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() > 3 {
            return attempt.error(io::Error::new(
                io::ErrorKind::TooManyLinks,
                "plus de trois redirections",
            ));
        }
        match validate_url_host(attempt.url(), allow_private) {
            Ok(()) => attempt.follow(),
            Err(error) => attempt.error(error),
        }
    })
}

fn refused_url_result(
    download_id: String,
    filename: String,
    url: String,
    error: &io::Error,
    progress: Option<&ProgressCallback>,
) -> DownloadResult {
    let message = format!("URL refusée: {error}");
    if let Some(callback) = progress {
        callback("failed", 0, &message);
    }
    DownloadResult {
        success: false,
        download_id,
        filename,
        filepath: None,
        size_bytes: 0,
        message,
        status: "failed".into(),
        status_code: None,
        error_kind: Some(ErrorKind::Auth),
        bytes_downloaded: 0,
        attempts: 0,
        resumed_from: 0,
        url: Some(url),
    }
}

impl Downloader {
    pub fn new(config: &DownloadConfig) -> Result<Self> {
        let mut builder = Client::builder()
            .connect_timeout(Duration::from_secs(config.connect_timeout_s.max(1)))
            .read_timeout(Duration::from_secs(config.chunk_timeout_s.max(1)))
            .redirect(redirect_policy(config.allow_private_hosts))
            .user_agent(USER_AGENT);
        if !config.allow_private_hosts {
            builder = builder.dns_resolver(Arc::new(PublicOnlyResolver));
        }
        let client = builder.build()?;
        Ok(Self {
            client,
            config: config.clone(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn download(
        &self,
        url: &str,
        timestamp: &str,
        output_dir: &Path,
        forced_filename: Option<&str>,
        progress: Option<ProgressCallback>,
    ) -> DownloadResult {
        let download_id = new_download_id();
        let job_label = format!("CSV-DL-{}", clean_timestamp(timestamp));
        let mut attempts = 0;
        let mut resumed_from = 0;
        let mut last_status_code = None;
        let mut last_error_kind = None;
        let mut last_message = "Download failed".to_string();

        let normalized = normalize_url(url);
        let mut modified_url = force_dl_query(&normalized);
        tracing::info!("DOWNLOAD [{job_label} ID: {download_id}]: départ depuis {modified_url}");

        if let Err(error) = validate_request_url(&modified_url, self.config.allow_private_hosts) {
            tracing::error!("DOWNLOAD [{job_label}]: {error}");
            let filename = resolve_target_filename(forced_filename, "", timestamp, &modified_url);
            return refused_url_result(
                download_id,
                filename,
                modified_url,
                &error,
                progress.as_ref(),
            );
        }

        let probe = self.probe(&modified_url).await;
        tracing::debug!(
            "DOWNLOAD [{job_label}]: HEAD status={:?} type='{}' length={:?} range={}",
            probe.status_code,
            if probe.content_type.is_empty() {
                "n/a"
            } else {
                &probe.content_type
            },
            probe.content_length,
            if probe.accept_ranges { "yes" } else { "no" }
        );
        if (!probe.content_type.is_empty() || !probe.content_disposition.is_empty())
            && !looks_like_zip(&probe.content_type, &probe.content_disposition)
        {
            let alternative = rewrite_dropbox_to_dl_host(&modified_url);
            if alternative != modified_url {
                if let Err(error) =
                    validate_request_url(&alternative, self.config.allow_private_hosts)
                {
                    tracing::error!("DOWNLOAD [{job_label}]: {error}");
                    let filename =
                        resolve_target_filename(forced_filename, "", timestamp, &alternative);
                    return refused_url_result(
                        download_id,
                        filename,
                        alternative,
                        &error,
                        progress.as_ref(),
                    );
                }
                tracing::info!("DOWNLOAD [{job_label}]: essai dl.dropboxusercontent.com");
                modified_url = alternative;
            }
        }

        let filename = resolve_target_filename(
            forced_filename,
            &probe.content_disposition,
            timestamp,
            &modified_url,
        );
        let (target_path, part_path, _reservation) = reserve_target_path(output_dir, &filename);
        let mut restart_required = false;

        for attempt in 1..=self.config.max_attempts.max(1) {
            attempts = attempt;
            if restart_required {
                discard_partial(&part_path, &job_label).await;
            }
            let offset = partial_size(&part_path).await;
            if offset > 0 {
                resumed_from = resumed_from.max(offset);
                tracing::info!(
                    "DOWNLOAD [{job_label}]: tentative {attempt}/{} - reprise à {}",
                    self.config.max_attempts,
                    format_bytes_human(offset)
                );
            }

            let outcome = self
                .stream_to_part(
                    &modified_url,
                    &part_path,
                    &target_path,
                    offset,
                    &job_label,
                    progress.clone(),
                )
                .await;
            last_status_code = outcome.status_code;

            if outcome.ok {
                let (finalized, error_kind, message) = self
                    .finalize_download(
                        &part_path,
                        &target_path,
                        &outcome.content_type,
                        &modified_url,
                        outcome.expected_total,
                    )
                    .await;
                if finalized {
                    let final_bytes = fs::metadata(&target_path)
                        .await
                        .map(|metadata| metadata.len())
                        .unwrap_or(0);
                    let success_message = format!(
                        "File {} ({}) downloaded",
                        target_path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("archive"),
                        format_bytes_human(final_bytes)
                    );
                    tracing::info!("DOWNLOAD [{job_label}]: {success_message}");
                    if let Some(callback) = &progress {
                        callback("completed", 100, &success_message);
                    }
                    return DownloadResult {
                        success: true,
                        download_id,
                        filename: target_path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or_default()
                            .to_string(),
                        filepath: Some(target_path),
                        size_bytes: final_bytes,
                        message: success_message,
                        status: "completed".into(),
                        status_code: outcome.status_code,
                        error_kind: None,
                        bytes_downloaded: outcome.total_on_disk,
                        attempts: attempt,
                        resumed_from,
                        url: Some(modified_url),
                    };
                }
                last_error_kind = Some(error_kind);
                last_message = message.clone();
                tracing::error!("DOWNLOAD [{job_label}]: {message}");
                if error_kind == ErrorKind::InvalidPayload {
                    discard_partial(&part_path, &job_label).await;
                    restart_required = false;
                    if offset == 0 || attempt >= self.config.max_attempts.max(1) {
                        break;
                    }
                    tracing::info!(
                        "DOWNLOAD [{job_label}]: reprise invalide, nouvel essai depuis zéro"
                    );
                } else {
                    restart_required = true;
                }
            } else {
                last_error_kind = outcome.error_kind;
                last_message = outcome.error_message;
                restart_required = outcome.restart_required;
                tracing::warn!(
                    "DOWNLOAD [{job_label}]: tentative {attempt}/{} échouée ({:?}, HTTP {:?}): {}",
                    self.config.max_attempts,
                    outcome.error_kind,
                    outcome.status_code,
                    last_message
                );
                if let Some(kind) = outcome.error_kind {
                    if !kind.retryable() {
                        break;
                    }
                }
                if restart_required {
                    discard_partial(&part_path, &job_label).await;
                    restart_required = false;
                }
            }

            if attempt < self.config.max_attempts {
                let delay = self.config.backoff_s * 2_f64.powi(attempt as i32 - 1);
                if delay > 0.0 {
                    tokio::time::sleep(Duration::from_secs_f64(delay)).await;
                }
            }
        }

        tracing::error!(
            "DOWNLOAD [{job_label}]: échec après {attempts} tentative(s) - {last_message} (kind={:?}, status={last_status_code:?})",
            last_error_kind
        );
        if let Some(callback) = &progress {
            callback("failed", 0, &last_message);
        }
        DownloadResult {
            success: false,
            download_id,
            filename: target_path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_string(),
            filepath: None,
            size_bytes: 0,
            message: last_message,
            status: "failed".into(),
            status_code: last_status_code,
            error_kind: last_error_kind,
            bytes_downloaded: 0,
            attempts,
            resumed_from,
            url: Some(modified_url),
        }
    }

    async fn probe(&self, url: &str) -> ProbeResult {
        if let Err(error) = validate_request_url(url, self.config.allow_private_hosts) {
            tracing::warn!("DOWNLOAD: HEAD refusé ({error})");
            return ProbeResult::default();
        }
        let request = self
            .client
            .head(url)
            .header(ACCEPT_ENCODING, "identity")
            .timeout(Duration::from_secs(self.config.probe_timeout_s.max(1)));
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => {
                tracing::warn!("DOWNLOAD: HEAD impossible ({error}), poursuite avec GET");
                return ProbeResult::default();
            }
        };
        ProbeResult {
            status_code: Some(response.status().as_u16()),
            content_type: header_string(&response, CONTENT_TYPE),
            content_disposition: header_string(&response, CONTENT_DISPOSITION),
            content_length: header_u64(&response, CONTENT_LENGTH),
            accept_ranges: response
                .headers()
                .get("accept-ranges")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.to_ascii_lowercase().contains("bytes")),
        }
    }

    async fn stream_to_part(
        &self,
        url: &str,
        part_path: &Path,
        target_path: &Path,
        offset: u64,
        job_label: &str,
        progress: Option<ProgressCallback>,
    ) -> StreamOutcome {
        let mut request = self.client.get(url).header(ACCEPT_ENCODING, "identity");
        if offset > 0 {
            request = request.header(RANGE, format!("bytes={offset}-"));
        }
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => return transport_failure(error, offset, self.config.chunk_timeout_s),
        };

        let status = response.status();
        let status_code = Some(status.as_u16());
        let content_type = header_string(&response, CONTENT_TYPE);
        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            return StreamOutcome {
                ok: false,
                status_code,
                error_kind: Some(ErrorKind::Incomplete),
                error_message: format!("Range {offset} rejected (HTTP 416)"),
                total_on_disk: offset,
                expected_total: None,
                content_type,
                restart_required: true,
            };
        }
        if status.is_client_error() || status.is_server_error() {
            let kind = classify_status_code(status);
            let reason = status.canonical_reason().unwrap_or_default();
            return StreamOutcome {
                ok: false,
                status_code,
                error_kind: Some(kind),
                error_message: format!(
                    "HTTP {} ({}) {} for url: {url}",
                    status.as_u16(),
                    kind.as_str(),
                    reason
                )
                .trim()
                .to_string(),
                total_on_disk: offset,
                expected_total: None,
                content_type,
                restart_required: false,
            };
        }

        let content_range_header = header_string(&response, CONTENT_RANGE);
        let (effective_offset, expected_total) = if status == StatusCode::PARTIAL_CONTENT {
            let Some(parsed) = parse_content_range(&content_range_header) else {
                return content_range_failure(
                    status_code,
                    content_type,
                    offset,
                    format!("Content-Range invalide ou absente: '{content_range_header}'"),
                );
            };
            if parsed.start != offset {
                return content_range_failure(
                    status_code,
                    content_type,
                    offset,
                    format!(
                        "Content-Range incohérent: début {} au lieu de {offset}",
                        parsed.start
                    ),
                );
            }
            let expected = parsed.total.or_else(|| {
                header_u64(&response, CONTENT_LENGTH).map(|len| offset.saturating_add(len))
            });
            (offset, expected)
        } else {
            if offset > 0 {
                tracing::info!("DOWNLOAD [{job_label}]: le serveur ignore Range - reprise à zéro");
            }
            (0, header_u64(&response, CONTENT_LENGTH))
        };
        let max_bytes = self.config.max_download_bytes;
        if expected_total.is_some_and(|total| total > max_bytes) || effective_offset > max_bytes {
            discard_partial(part_path, job_label).await;
            return too_large_failure(status_code, content_type, expected_total, max_bytes);
        }

        let mut file = if effective_offset > 0 {
            match OpenOptions::new().append(true).open(part_path).await {
                Ok(file) => file,
                Err(error) => return local_io_failure(error, effective_offset),
            }
        } else {
            match File::create(part_path).await {
                Ok(file) => file,
                Err(error) => return local_io_failure(error, effective_offset),
            }
        };

        let display_name = target_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("archive");
        let mut last_emit = Instant::now()
            .checked_sub(Duration::from_secs(3600))
            .unwrap_or_else(Instant::now);
        let mut written = 0_u64;
        if let Some(callback) = &progress {
            let start = expected_total
                .map(|total| ((effective_offset as f64 / total as f64) * 100.0) as u32)
                .unwrap_or(0);
            callback(
                "downloading",
                start.min(100),
                &format!("Starting download of {display_name}"),
            );
        }

        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let bytes = match chunk {
                Ok(bytes) => bytes,
                Err(error) => {
                    return transport_failure(
                        error,
                        effective_offset + written,
                        self.config.chunk_timeout_s,
                    )
                }
            };
            if bytes.is_empty() {
                continue;
            }
            let projected = (bytes.len() as u64)
                .checked_add(effective_offset)
                .and_then(|value| value.checked_add(written));
            if projected.is_none_or(|total| total > max_bytes) {
                drop(file);
                discard_partial(part_path, job_label).await;
                return too_large_failure(status_code, content_type, None, max_bytes);
            }
            if let Err(error) = file.write_all(&bytes).await {
                return local_io_failure(error, effective_offset + written);
            }
            written += bytes.len() as u64;
            if let Some(callback) = &progress {
                if let Some(total) = expected_total {
                    if last_emit.elapsed()
                        >= Duration::from_secs_f64(self.config.progress_min_interval_s)
                    {
                        last_emit = Instant::now();
                        let done = effective_offset + written;
                        let percentage =
                            ((done as f64 / total.max(1) as f64) * 100.0).min(100.0) as u32;
                        callback(
                            "downloading",
                            percentage,
                            &format!(
                                "{} / {}",
                                format_bytes_human(done),
                                format_bytes_human(total)
                            ),
                        );
                    }
                }
            }
        }
        if let Err(error) = file.flush().await {
            return local_io_failure(error, effective_offset + written);
        }
        // Le renommage final ne suffit pas : sans fsync, une coupure peut
        // laisser un .zip tronqué alors que l'historique SQLite a déjà
        // enregistré l'URL comme téléchargée.
        if let Err(error) = file.sync_all().await {
            return local_io_failure(error, effective_offset + written);
        }

        let total_on_disk = effective_offset + written;
        if let Some(expected) = expected_total {
            if total_on_disk != expected {
                return StreamOutcome {
                    ok: false,
                    status_code,
                    error_kind: Some(ErrorKind::Incomplete),
                    error_message: format!(
                        "Incomplete download: {total_on_disk} bytes received, {expected} expected"
                    ),
                    total_on_disk,
                    expected_total,
                    content_type,
                    restart_required: total_on_disk > expected,
                };
            }
        }

        StreamOutcome {
            ok: true,
            status_code,
            error_kind: None,
            error_message: String::new(),
            total_on_disk,
            expected_total,
            content_type,
            restart_required: false,
        }
    }

    async fn finalize_download(
        &self,
        part_path: &Path,
        target_path: &Path,
        content_type: &str,
        url: &str,
        expected_size: Option<u64>,
    ) -> (bool, ErrorKind, String) {
        let final_bytes = match fs::metadata(part_path).await {
            Ok(metadata) => metadata.len(),
            Err(_) => {
                return (
                    false,
                    ErrorKind::Incomplete,
                    format!(
                        "Downloaded data missing for {}",
                        target_path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("archive")
                    ),
                )
            }
        };
        if let Some(expected) = expected_size {
            if final_bytes != expected {
                return (
                    false,
                    ErrorKind::Incomplete,
                    format!(
                        "Incomplete download: {final_bytes} bytes received, {expected} expected"
                    ),
                );
            }
        }
        let expected_zip = target_path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
            || content_type.to_ascii_lowercase().contains("zip")
            || url.to_ascii_lowercase().contains(".zip");
        if !self
            .validate_download(part_path, content_type, url, final_bytes, expected_zip)
            .await
        {
            return (
                false,
                ErrorKind::InvalidPayload,
                format!(
                    "Invalid ZIP response (Content-Type='{content_type}', Size={final_bytes} bytes)"
                ),
            );
        }
        if let Err(error) = fs::rename(part_path, target_path).await {
            return (
                false,
                ErrorKind::LocalIo,
                format!(
                    "Unable to finalize {}: {error}",
                    target_path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("archive")
                ),
            );
        }
        // Le fichier est déjà synchronisé ; l'échec de fsync du répertoire
        // reste non bloquant, comme dans `fsutil::publish`.
        workflow_core::fsutil::sync_parent(target_path);
        (true, ErrorKind::Internal, String::new())
    }

    async fn validate_download(
        &self,
        path: &Path,
        content_type: &str,
        url: &str,
        size_bytes: u64,
        expected_zip: bool,
    ) -> bool {
        if size_bytes == 0 {
            return false;
        }
        let content_type = content_type.to_ascii_lowercase();
        if content_type.contains("text/html")
            || content_type.contains("application/json")
            || content_type.contains("text/xml")
            || content_type.contains("application/xml")
        {
            return false;
        }
        let is_folder_link = url.to_ascii_lowercase().contains("/scl/fo/");
        let looks_like_zip = content_type.contains("zip") || content_type.contains("octet-stream");
        if is_folder_link && (size_bytes < self.config.min_zip_bytes || !looks_like_zip) {
            return false;
        }
        if expected_zip && self.config.validate_zip {
            return is_valid_zip_payload(path).await;
        }
        true
    }
}

fn transport_failure(
    error: reqwest::Error,
    total_on_disk: u64,
    chunk_timeout_s: u64,
) -> StreamOutcome {
    let io_kind = error_io_kind(&error);
    let kind = if error.is_timeout() {
        ErrorKind::Stalled
    } else if io_kind == Some(io::ErrorKind::PermissionDenied) {
        ErrorKind::Auth
    } else if error.is_body() {
        ErrorKind::Incomplete
    } else {
        ErrorKind::Network
    };
    let message = match kind {
        ErrorKind::Stalled => format!(
            "Download stalled (timeout after {chunk_timeout_s}s with no data received): {error}"
        ),
        ErrorKind::Auth => format!("URL refusée: {error}"),
        ErrorKind::Incomplete => format!("Incomplete download: {error}"),
        _ => format!("Network error: {error}"),
    };
    StreamOutcome {
        ok: false,
        status_code: None,
        error_kind: Some(kind),
        error_message: message,
        total_on_disk,
        expected_total: None,
        content_type: String::new(),
        restart_required: false,
    }
}

fn error_io_kind(error: &reqwest::Error) -> Option<io::ErrorKind> {
    let mut source = std::error::Error::source(error);
    while let Some(current) = source {
        if let Some(io_error) = current.downcast_ref::<io::Error>() {
            return Some(io_error.kind());
        }
        source = current.source();
    }
    None
}

fn content_range_failure(
    status_code: Option<u16>,
    content_type: String,
    offset: u64,
    message: String,
) -> StreamOutcome {
    let restart_required = offset > 0;
    StreamOutcome {
        ok: false,
        status_code,
        error_kind: Some(if restart_required {
            ErrorKind::Incomplete
        } else {
            ErrorKind::InvalidPayload
        }),
        error_message: message,
        total_on_disk: offset,
        expected_total: None,
        content_type,
        restart_required,
    }
}

fn too_large_failure(
    status_code: Option<u16>,
    content_type: String,
    expected_total: Option<u64>,
    max_bytes: u64,
) -> StreamOutcome {
    let announced = expected_total
        .map(|total| format!(" ({total} octets annoncés)"))
        .unwrap_or_default();
    StreamOutcome {
        ok: false,
        status_code,
        error_kind: Some(ErrorKind::TooLarge),
        error_message: format!("Download exceeds max_download_bytes ({max_bytes}){announced}"),
        total_on_disk: 0,
        expected_total,
        content_type,
        restart_required: false,
    }
}

fn local_io_failure(error: std::io::Error, total_on_disk: u64) -> StreamOutcome {
    StreamOutcome {
        ok: false,
        status_code: None,
        error_kind: Some(ErrorKind::LocalIo),
        error_message: format!("Local write error: {error}"),
        total_on_disk,
        expected_total: None,
        content_type: String::new(),
        restart_required: false,
    }
}

fn classify_status_code(status: StatusCode) -> ErrorKind {
    match status.as_u16() {
        404 | 410 => ErrorKind::NotFound,
        401 | 403 => ErrorKind::Auth,
        _ => ErrorKind::HttpError,
    }
}

fn header_string(response: &reqwest::Response, name: reqwest::header::HeaderName) -> String {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

fn header_u64(response: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<u64> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ContentRange {
    start: u64,
    total: Option<u64>,
}

fn parse_content_range(value: &str) -> Option<ContentRange> {
    let (unit, rest) = value.trim().split_once(' ')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start = start.trim().parse::<u64>().ok()?;
    let end = end.trim().parse::<u64>().ok()?;
    if end < start {
        return None;
    }
    let total = match total.trim() {
        "*" => None,
        other => Some(other.parse::<u64>().ok()?),
    };
    if total.is_some_and(|total| end >= total) {
        return None;
    }
    Some(ContentRange { start, total })
}

fn force_dl_query(raw: &str) -> String {
    let Ok(mut url) = reqwest::Url::parse(raw) else {
        return raw.to_string();
    };
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    if !pairs
        .iter()
        .any(|(key, value)| key.eq_ignore_ascii_case("dl") && value == "0")
    {
        return raw.to_string();
    }
    {
        let mut query = url.query_pairs_mut();
        query.clear();
        for (key, value) in pairs {
            if key.eq_ignore_ascii_case("dl") {
                query.append_pair(&key, "1");
            } else {
                query.append_pair(&key, &value);
            }
        }
    }
    url.to_string()
}

pub fn looks_like_zip(content_type: &str, content_disposition: &str) -> bool {
    if content_type.is_empty() && content_disposition.is_empty() {
        return false;
    }
    let content_type = content_type.to_ascii_lowercase();
    let content_disposition = content_disposition.to_ascii_lowercase();
    content_type.contains("zip")
        || content_type.contains("octet-stream")
        || content_disposition.contains("filename")
}

pub fn sanitize_filename(value: &str, max_length: usize) -> String {
    let mut sanitized: String = value
        .trim()
        .replace(' ', "_")
        .chars()
        .filter(|character| character.is_alphanumeric() || matches!(character, '_' | '-' | '.'))
        .collect();
    while sanitized.starts_with('.') {
        sanitized.remove(0);
    }
    if sanitized.is_empty() || sanitized == "." || sanitized == ".." {
        sanitized = "fichier_sans_nom_valide".into();
    }
    if sanitized.chars().count() > max_length {
        let path = Path::new(&sanitized);
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| format!(".{extension}"))
            .unwrap_or_default();
        let stem_length = max_length.saturating_sub(extension.chars().count());
        let stem: String = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("fichier")
            .chars()
            .take(stem_length)
            .collect();
        sanitized = format!("{stem}{extension}");
    }
    sanitized
}

pub fn resolve_target_filename(
    forced_filename: Option<&str>,
    content_disposition: &str,
    timestamp: &str,
    url: &str,
) -> String {
    let filename = if let Some(forced) = forced_filename.filter(|value| !value.trim().is_empty()) {
        let name = Path::new(forced.trim())
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(forced.trim());
        let mut safe = sanitize_filename(name, 230);
        if is_dropbox_folder(url) && !has_archive_extension(&safe) {
            safe = replace_extension_with_zip(&safe);
        }
        safe
    } else {
        extract_filename(content_disposition, timestamp, url)
    };
    if is_dropbox_folder(url) && !has_archive_extension(&filename) {
        replace_extension_with_zip(&filename)
    } else {
        filename
    }
}

fn extract_filename(content_disposition: &str, timestamp: &str, url: &str) -> String {
    let default = format!("download_{}", clean_timestamp(timestamp));
    let utf8 = utf8_filename_regex();
    let simple = quoted_filename_regex();
    let mut filename = if content_disposition.is_empty() {
        default
    } else if let Some(captures) = utf8.captures(content_disposition) {
        let decoded = percent_encoding::percent_decode_str(&captures[1])
            .decode_utf8_lossy()
            .to_string();
        sanitize_filename(&decoded, 230)
    } else if let Some(captures) = simple.captures(content_disposition) {
        let extracted = &captures[1];
        let decoded = if extracted.contains('%') {
            percent_encoding::percent_decode_str(extracted)
                .decode_utf8_lossy()
                .to_string()
        } else {
            extracted.to_string()
        };
        sanitize_filename(&decoded, 230)
    } else {
        default
    };
    if is_dropbox_folder(url) && !has_archive_extension(&filename) {
        filename = replace_extension_with_zip(&filename);
    }
    filename
}

fn is_dropbox_folder(url: &str) -> bool {
    url.to_ascii_lowercase().contains("dropbox.com/scl/fo/")
}

fn has_archive_extension(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    [".zip", ".rar", ".7z", ".tar", ".gz", ".bz2"]
        .iter()
        .any(|extension| lower.ends_with(extension))
}

fn replace_extension_with_zip(filename: &str) -> String {
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(filename);
    format!("{stem}.zip")
}

struct TargetReservation {
    key: PathBuf,
}

impl Drop for TargetReservation {
    fn drop(&mut self) {
        active_targets().lock().remove(&self.key);
    }
}

fn active_targets() -> &'static Mutex<HashSet<PathBuf>> {
    static ACTIVE: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Réserve atomiquement un couple destination/`.part` libre, en tenant compte
/// des téléchargements concurrents du même processus. Un `.part` existant non
/// réservé est conservé pour permettre la reprise HTTP.
fn reserve_target_path(output_dir: &Path, filename: &str) -> (PathBuf, PathBuf, TargetReservation) {
    let canonical_dir =
        std::fs::canonicalize(output_dir).unwrap_or_else(|_| output_dir.to_path_buf());
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("archive");
    let suffix = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| format!(".{extension}"))
        .unwrap_or_default();
    let mut counter = 0_u64;
    loop {
        let candidate = if counter == 0 {
            filename.to_string()
        } else {
            format!("{stem}_{counter}{suffix}")
        };
        let target = output_dir.join(&candidate);
        let key = canonical_dir.join(&candidate);
        let mut active = active_targets().lock();
        if active.contains(&key) || target.exists() {
            counter += 1;
            continue;
        }
        active.insert(key.clone());
        drop(active);
        let part = part_path_for(&target);
        return (target, part, TargetReservation { key });
    }
}

pub fn format_bytes_human(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes}B");
    }
    let kilobytes = bytes as f64 / 1024.0;
    if kilobytes < 1024.0 {
        return format!("{kilobytes:.1}KB");
    }
    format!("{:.1}MB", kilobytes / 1024.0)
}

async fn is_valid_zip_payload(path: &Path) -> bool {
    let metadata = match fs::metadata(path).await {
        Ok(metadata) => metadata,
        Err(_) => return false,
    };
    if metadata.len() < 22 {
        return false;
    }
    let mut file = match File::open(path).await {
        Ok(file) => file,
        Err(_) => return false,
    };
    let mut header = [0_u8; 4];
    use tokio::io::AsyncReadExt;
    if file.read_exact(&mut header).await.is_err() || &header[..2] != b"PK" {
        return false;
    }
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        std::fs::File::open(path)
            .ok()
            .and_then(|file| zip::ZipArchive::new(file).ok())
            .is_some()
    })
    .await
    .unwrap_or(false)
}

fn part_path_for(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("archive");
    target.with_file_name(format!("{name}.part"))
}

async fn partial_size(part: &Path) -> u64 {
    fs::metadata(part)
        .await
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

async fn discard_partial(part: &Path, job_label: &str) {
    if fs::metadata(part).await.is_ok() {
        if let Err(error) = fs::remove_file(part).await {
            tracing::warn!("DOWNLOAD [{job_label}]: suppression de .part impossible: {error}");
        } else {
            tracing::info!(
                "DOWNLOAD [{job_label}]: fichier partiel supprimé ({})",
                part.display()
            );
        }
    }
}

fn clean_timestamp(timestamp: &str) -> String {
    timestamp
        .replace('/', "")
        .replace(' ', "_")
        .replace(':', "")
}

fn new_download_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let mixed = nanos ^ counter.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    format!("csv_{:08x}", (mixed & 0xffff_ffff) as u32)
}

fn utf8_filename_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r#"(?i)filename\*=UTF-8''([^;\n\r]+)"#).expect("motif filename UTF-8")
    })
}

fn quoted_filename_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r#"(?i)filename="([^"]+)""#).expect("motif filename"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::extract::State;
    use axum::http::{HeaderMap, HeaderValue, StatusCode as AxumStatus};
    use axum::response::Response;
    use axum::routing::get;
    use axum::Router;
    use std::io::{Cursor, Write};
    use std::sync::atomic::AtomicUsize;

    fn zip_bytes(size: usize) -> Vec<u8> {
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            writer
                .start_file(
                    "payload.bin",
                    zip::write::SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Stored),
                )
                .unwrap();
            writer.write_all(&vec![0_u8; size]).unwrap();
            writer.finish().unwrap();
        }
        buffer.into_inner()
    }

    #[derive(Clone)]
    struct MockState {
        payload: Arc<Vec<u8>>,
        ignore_range: bool,
        status: u16,
        content_type: &'static str,
        force_length: Option<u64>,
        reject_first_get: bool,
        requests: Arc<AtomicUsize>,
    }

    async fn mock_handler(
        method: axum::http::Method,
        State(state): State<MockState>,
        headers: HeaderMap,
    ) -> Response {
        let request_index = if method == axum::http::Method::GET {
            state.requests.fetch_add(1, Ordering::SeqCst)
        } else {
            0
        };
        if state.reject_first_get && request_index == 0 {
            return Response::builder()
                .status(AxumStatus::RANGE_NOT_SATISFIABLE)
                .body(Body::empty())
                .unwrap();
        }
        if state.status >= 400 {
            return Response::builder()
                .status(state.status)
                .body(Body::empty())
                .unwrap();
        }
        let total = state.payload.len();
        let range = headers
            .get("range")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("bytes="))
            .and_then(|value| value.split('-').next())
            .and_then(|value| value.parse::<usize>().ok());
        let (status, body, content_range, length) = match range {
            Some(offset) if !state.ignore_range && offset < total => (
                AxumStatus::PARTIAL_CONTENT,
                state.payload[offset..].to_vec(),
                Some(format!("bytes {offset}-{}/{total}", total - 1)),
                total - offset,
            ),
            _ => (AxumStatus::OK, (*state.payload).clone(), None, total),
        };
        let mut builder = Response::builder()
            .status(status)
            .header("content-type", state.content_type)
            .header(
                "content-length",
                state.force_length.unwrap_or(length as u64).to_string(),
            )
            .header("accept-ranges", "bytes")
            .header(
                "content-disposition",
                "attachment; filename=\"153 Camille.zip\"",
            );
        if let Some(content_range) = content_range {
            builder = builder.header("content-range", content_range);
        }
        builder.body(Body::from(body)).unwrap()
    }

    async fn spawn_mock(state: MockState) -> (String, tokio::task::JoinHandle<()>) {
        let app = Router::new()
            .route("/file", get(mock_handler).head(mock_handler))
            .with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("http://{address}/file"), handle)
    }

    fn downloader() -> Downloader {
        let config = DownloadConfig {
            allow_private_hosts: true,
            backoff_s: 0.0,
            ..DownloadConfig::default()
        };
        Downloader::new(&config).unwrap()
    }

    #[test]
    fn given_private_addresses_when_classified_then_rejected() {
        for address in [
            "127.0.0.1",
            "10.0.0.1",
            "192.168.1.1",
            "169.254.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fe80::1",
            "fc00::1",
        ] {
            assert!(!is_public_ip(address.parse().unwrap()), "{address}");
        }
        assert!(is_public_ip("93.184.216.34".parse().unwrap()));
        assert!(is_public_ip(
            "2606:2800:220:1:248:1893:25c8:1946".parse().unwrap()
        ));
    }

    #[tokio::test]
    async fn given_localhost_when_public_resolver_then_rejected() {
        use reqwest::dns::Resolve;
        let name = "localhost".parse().unwrap();
        assert!(PublicOnlyResolver.resolve(name).await.is_err());
    }

    #[tokio::test]
    async fn refuses_private_literal_ip_before_any_network_call() {
        let config = DownloadConfig {
            allow_private_hosts: false,
            backoff_s: 0.0,
            max_attempts: 1,
            ..DownloadConfig::default()
        };
        let downloader = Downloader::new(&config).unwrap();
        let dir = tempfile::tempdir().unwrap();
        for url in [
            "http://127.0.0.1:5003/fichier.zip",
            "http://192.168.1.5/fichier.zip",
            "http://10.0.0.1/fichier.zip",
        ] {
            let result = downloader
                .download(
                    url,
                    "2026-11-16 10:00:00",
                    dir.path(),
                    Some("refuse.zip"),
                    None,
                )
                .await;
            assert!(!result.success, "{url}");
            assert_eq!(result.error_kind, Some(ErrorKind::Auth), "{url}");
            assert_eq!(result.status_code, None, "{url}");
            assert_eq!(result.attempts, 0, "{url}");
            assert!(!dir.path().join("refuse.zip").exists(), "{url}");
            assert!(!dir.path().join("refuse.zip.part").exists(), "{url}");
        }
        for url in [
            "http://127.0.0.1:5003/fichier.zip",
            "http://192.168.1.5/fichier.zip",
        ] {
            let parsed = reqwest::Url::parse(url).unwrap();
            assert!(validate_url_host(&parsed, true).is_ok(), "{url}");
        }
    }

    #[tokio::test]
    async fn refuses_redirect_to_private_literal_ip() {
        async fn redirect() -> Response {
            Response::builder()
                .status(AxumStatus::FOUND)
                .header("location", "http://192.168.1.5/fichier.zip")
                .body(Body::empty())
                .unwrap()
        }
        let app = Router::new().route("/redirect", get(redirect).head(redirect));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let config = DownloadConfig {
            allow_private_hosts: false,
            backoff_s: 0.0,
            max_attempts: 3,
            ..DownloadConfig::default()
        };
        // Le nom public est résolu vers le mock local : l'URL initiale passe
        // le filtre, seule la cible de la redirection doit être refusée.
        let client = Client::builder()
            .redirect(redirect_policy(false))
            .resolve("public.example", address)
            .no_proxy()
            .build()
            .unwrap();
        let downloader = Downloader { client, config };
        let dir = tempfile::tempdir().unwrap();
        let url = format!("http://public.example:{}/redirect", address.port());
        let result = downloader
            .download(
                &url,
                "2026-11-16 10:00:00",
                dir.path(),
                Some("redirige.zip"),
                None,
            )
            .await;
        handle.abort();
        assert!(!result.success);
        assert_eq!(
            result.error_kind,
            Some(ErrorKind::Auth),
            "{}",
            result.message
        );
        assert_eq!(result.attempts, 1);
        assert!(!dir.path().join("redirige.zip").exists());
        assert!(!dir.path().join("redirige.zip.part").exists());
    }

    #[test]
    fn sanitizes_and_extracts_filenames() {
        assert_eq!(sanitize_filename("61 Camille.zip", 230), "61_Camille.zip");
        assert_eq!(sanitize_filename(".", 230), "fichier_sans_nom_valide");
        assert_eq!(sanitize_filename("..", 230), "fichier_sans_nom_valide");
        assert_eq!(sanitize_filename(".cache.zip", 230), "cache.zip");
        assert_eq!(
            resolve_target_filename(Some(".."), "", "2024-01-01", ""),
            "fichier_sans_nom_valide"
        );
        assert_eq!(
            extract_filename("attachment; filename=\"test_file.zip\"", "2024-01-01", ""),
            "test_file.zip"
        );
        assert_eq!(
            extract_filename(
                "attachment; filename*=UTF-8''test%20file.zip",
                "2024-01-01",
                ""
            ),
            "test_file.zip"
        );
        assert_eq!(
            extract_filename(
                "attachment; filename=\"folder\"",
                "2024-01-01",
                "https://www.dropbox.com/scl/fo/abc"
            ),
            "folder.zip"
        );
        assert!(extract_filename("", "2024/01/01 12:00:00", "").starts_with("download_20240101"));
    }

    #[test]
    fn resolves_conflicts_with_a_counter() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("test.zip"), b"x").unwrap();
        let (path, part, _reservation) = reserve_target_path(dir.path(), "test.zip");
        assert_eq!(path.file_name().unwrap(), "test_1.zip");
        assert_eq!(part.file_name().unwrap(), "test_1.zip.part");
    }

    #[test]
    fn reservation_skips_more_than_one_thousand_existing_targets() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("test.zip"), b"x").unwrap();
        for counter in 1..=1000 {
            std::fs::write(dir.path().join(format!("test_{counter}.zip")), b"x").unwrap();
        }
        let (path, part, _reservation) = reserve_target_path(dir.path(), "test.zip");
        assert_eq!(path.file_name().unwrap(), "test_1001.zip");
        assert_eq!(part.file_name().unwrap(), "test_1001.zip.part");
    }

    #[test]
    fn reservation_blocks_a_second_concurrent_target() {
        let dir = tempfile::tempdir().unwrap();
        let (first, _, first_guard) = reserve_target_path(dir.path(), "same.zip");
        let (second, _, second_guard) = reserve_target_path(dir.path(), "same.zip");
        assert_eq!(first.file_name().unwrap(), "same.zip");
        assert_eq!(second.file_name().unwrap(), "same_1.zip");
        drop(first_guard);
        drop(second_guard);
    }

    #[test]
    fn force_dl_query_only_rewrites_the_dl_parameter() {
        let untouched = "https://example.com/file.zip?mdl=0&x=dl%3D0";
        assert_eq!(force_dl_query(untouched), untouched);
        assert_eq!(
            force_dl_query("https://example.com/file.zip?dl=0&mdl=0"),
            "https://example.com/file.zip?dl=1&mdl=0"
        );
    }

    #[test]
    fn parses_strict_content_ranges() {
        let parsed = parse_content_range("bytes 500-4095/4096").unwrap();
        assert_eq!(parsed.start, 500);
        assert_eq!(parsed.total, Some(4096));
        assert_eq!(parse_content_range("bytes */4096"), None);
        assert_eq!(parse_content_range("bytes 4096-500/8192"), None);
        assert_eq!(parse_content_range("bytes 0-4096/4096"), None);
        assert_eq!(parse_content_range("bytes 0-99/*").unwrap().total, None);
    }

    #[tokio::test]
    async fn downloads_and_validates_a_zip() {
        let payload = zip_bytes(2048);
        let state = MockState {
            payload: Arc::new(payload.clone()),
            ignore_range: false,
            status: 200,
            content_type: "application/zip",
            force_length: None,
            reject_first_get: false,
            requests: Arc::new(AtomicUsize::new(0)),
        };
        let (url, handle) = spawn_mock(state).await;
        let dir = tempfile::tempdir().unwrap();
        let result = downloader()
            .download(
                &url,
                "2026-09-21 16:47:14",
                dir.path(),
                Some("153 Camille.zip"),
                None,
            )
            .await;
        handle.abort();
        assert!(result.success, "{}", result.message);
        assert_eq!(result.filename, "153_Camille.zip");
        assert_eq!(
            std::fs::read(dir.path().join("153_Camille.zip")).unwrap(),
            payload
        );
        assert!(!dir.path().join("153_Camille.zip.part").exists());
    }

    #[tokio::test]
    async fn concurrent_downloads_with_same_filename_reserve_distinct_targets() {
        let payload = zip_bytes(2048);
        let state = MockState {
            payload: Arc::new(payload.clone()),
            ignore_range: false,
            status: 200,
            content_type: "application/zip",
            force_length: None,
            reject_first_get: false,
            requests: Arc::new(AtomicUsize::new(0)),
        };
        let (url, handle) = spawn_mock(state).await;
        let dir = tempfile::tempdir().unwrap();
        let downloader = downloader();
        let (first, second) = tokio::join!(
            downloader.download(
                &url,
                "2026-09-21 16:47:14",
                dir.path(),
                Some("same.zip"),
                None,
            ),
            downloader.download(
                &url,
                "2026-09-21 16:47:14",
                dir.path(),
                Some("same.zip"),
                None,
            )
        );
        handle.abort();
        assert!(first.success, "{}", first.message);
        assert!(second.success, "{}", second.message);
        let mut names = vec![first.filename.clone(), second.filename.clone()];
        names.sort();
        assert_eq!(
            names,
            vec!["same.zip".to_string(), "same_1.zip".to_string()]
        );
        assert_eq!(
            std::fs::read(dir.path().join(&first.filename)).unwrap(),
            payload
        );
        assert_eq!(
            std::fs::read(dir.path().join(&second.filename)).unwrap(),
            payload
        );
    }

    #[tokio::test]
    async fn rejects_download_above_max_download_bytes() {
        let state = MockState {
            payload: Arc::new(zip_bytes(2048)),
            ignore_range: false,
            status: 200,
            content_type: "application/zip",
            force_length: None,
            reject_first_get: false,
            requests: Arc::new(AtomicUsize::new(0)),
        };
        let (url, handle) = spawn_mock(state).await;
        let dir = tempfile::tempdir().unwrap();
        let config = DownloadConfig {
            allow_private_hosts: true,
            backoff_s: 0.0,
            max_download_bytes: 1024,
            ..DownloadConfig::default()
        };
        let downloader = Downloader::new(&config).unwrap();
        let result = downloader
            .download(
                &url,
                "2026-09-21 16:47:14",
                dir.path(),
                Some("too_big.zip"),
                None,
            )
            .await;
        handle.abort();
        assert!(!result.success);
        assert_eq!(result.error_kind, Some(ErrorKind::TooLarge));
        assert_eq!(result.attempts, 1);
        assert!(!dir.path().join("too_big.zip").exists());
        assert!(!dir.path().join("too_big.zip.part").exists());
    }

    #[tokio::test]
    async fn caps_chunked_body_without_content_length() {
        use axum::body::Bytes;
        use futures_util::stream;
        let chunk = vec![b'x'; 2048];
        let app = Router::new().route(
            "/file",
            get(move || {
                let chunk = chunk.clone();
                async move {
                    let stream = stream::iter(vec![Ok::<_, std::io::Error>(Bytes::from(chunk))]);
                    Response::builder()
                        .status(200)
                        .header("content-type", "application/zip")
                        .body(Body::from_stream(stream))
                        .unwrap()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let config = DownloadConfig {
            allow_private_hosts: true,
            backoff_s: 0.0,
            max_download_bytes: 1024,
            ..DownloadConfig::default()
        };
        let downloader = Downloader::new(&config).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let result = downloader
            .download(
                &format!("http://{address}/file"),
                "2026-09-21 16:47:14",
                dir.path(),
                Some("chunked.zip"),
                None,
            )
            .await;
        handle.abort();
        assert!(!result.success);
        assert_eq!(result.error_kind, Some(ErrorKind::TooLarge));
        assert!(!dir.path().join("chunked.zip").exists());
        assert!(!dir.path().join("chunked.zip.part").exists());
    }

    #[tokio::test]
    async fn retries_from_zero_when_a_resumed_payload_is_invalid() {
        let payload = zip_bytes(4096);
        let state = MockState {
            payload: Arc::new(payload.clone()),
            ignore_range: false,
            status: 200,
            content_type: "application/zip",
            force_length: None,
            reject_first_get: false,
            requests: Arc::new(AtomicUsize::new(0)),
        };
        let (url, handle) = spawn_mock(state).await;
        let dir = tempfile::tempdir().unwrap();
        let mut corrupt_prefix = payload[..500].to_vec();
        corrupt_prefix[..4].copy_from_slice(b"XXXX");
        std::fs::write(dir.path().join("199_Camille.zip.part"), corrupt_prefix).unwrap();
        let result = downloader()
            .download(
                &url,
                "2026-09-21 16:47:14",
                dir.path(),
                Some("199 Camille.zip"),
                None,
            )
            .await;
        handle.abort();
        assert!(result.success, "{}", result.message);
        assert_eq!(result.attempts, 2);
        assert_eq!(
            std::fs::read(dir.path().join("199_Camille.zip")).unwrap(),
            payload
        );
        assert!(!dir.path().join("199_Camille.zip.part").exists());
    }

    #[tokio::test]
    async fn restarts_when_resumed_content_range_is_mismatched() {
        let payload = zip_bytes(2048);
        let shared = payload.clone();
        let app = Router::new().route(
            "/file",
            get(move |headers: HeaderMap| {
                let payload = shared.clone();
                async move {
                    if headers.contains_key("range") {
                        Response::builder()
                            .status(206)
                            .header("content-type", "application/zip")
                            .header(
                                "content-range",
                                format!("bytes 0-{}/{}", payload.len() - 1, payload.len()),
                            )
                            .body(Body::from(payload))
                            .unwrap()
                    } else {
                        Response::builder()
                            .status(200)
                            .header("content-type", "application/zip")
                            .header("content-length", payload.len().to_string())
                            .body(Body::from(payload))
                            .unwrap()
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("200_Camille.zip.part"), &payload[..500]).unwrap();
        let result = downloader()
            .download(
                &format!("http://{address}/file"),
                "2026-09-21 16:47:14",
                dir.path(),
                Some("200 Camille.zip"),
                None,
            )
            .await;
        handle.abort();
        assert!(result.success, "{}", result.message);
        assert_eq!(result.attempts, 2);
        assert_eq!(
            std::fs::read(dir.path().join("200_Camille.zip")).unwrap(),
            payload
        );
    }

    #[tokio::test]
    async fn ignores_content_range_header_on_full_200_response() {
        let payload = zip_bytes(2048);
        let shared = payload.clone();
        let app = Router::new().route(
            "/file",
            get(move || {
                let payload = shared.clone();
                async move {
                    Response::builder()
                        .status(200)
                        .header("content-type", "application/zip")
                        .header(
                            "content-range",
                            format!("bytes 500-{}/{}", payload.len() - 1, payload.len()),
                        )
                        .header("content-length", payload.len().to_string())
                        .body(Body::from(payload))
                        .unwrap()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("201_Camille.zip.part"), b"stale").unwrap();
        let result = downloader()
            .download(
                &format!("http://{address}/file"),
                "2026-09-21 16:47:14",
                dir.path(),
                Some("201 Camille.zip"),
                None,
            )
            .await;
        handle.abort();
        assert!(result.success, "{}", result.message);
        assert_eq!(
            std::fs::read(dir.path().join("201_Camille.zip")).unwrap(),
            payload
        );
    }

    #[tokio::test]
    async fn resumes_an_existing_part_with_range() {
        let payload = zip_bytes(4096);
        let state = MockState {
            payload: Arc::new(payload.clone()),
            ignore_range: false,
            status: 200,
            content_type: "application/zip",
            force_length: None,
            reject_first_get: false,
            requests: Arc::new(AtomicUsize::new(0)),
        };
        let (url, handle) = spawn_mock(state).await;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("197_Camille.zip.part"), &payload[..500]).unwrap();
        let result = downloader()
            .download(
                &url,
                "2026-09-21 16:47:14",
                dir.path(),
                Some("197 Camille.zip"),
                None,
            )
            .await;
        handle.abort();
        assert!(result.success, "{}", result.message);
        assert_eq!(result.resumed_from, 500);
        assert_eq!(
            std::fs::read(dir.path().join("197_Camille.zip")).unwrap(),
            payload
        );
    }

    #[tokio::test]
    async fn restarts_when_range_is_rejected() {
        let payload = zip_bytes(2048);
        let state = MockState {
            payload: Arc::new(payload.clone()),
            ignore_range: false,
            status: 200,
            content_type: "application/zip",
            force_length: None,
            reject_first_get: true,
            requests: Arc::new(AtomicUsize::new(0)),
        };
        let (url, handle) = spawn_mock(state).await;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("108_Camille.zip.part"), b"garbage").unwrap();
        let result = downloader()
            .download(
                &url,
                "2026-09-21 11:15:38",
                dir.path(),
                Some("108 Camille.zip"),
                None,
            )
            .await;
        handle.abort();
        assert!(result.success, "{}", result.message);
        assert_eq!(
            std::fs::read(dir.path().join("108_Camille.zip")).unwrap(),
            payload
        );
    }

    #[tokio::test]
    async fn ignores_range_when_the_server_sends_the_full_body() {
        let payload = zip_bytes(2048);
        let state = MockState {
            payload: Arc::new(payload.clone()),
            ignore_range: true,
            status: 200,
            content_type: "application/zip",
            force_length: None,
            reject_first_get: false,
            requests: Arc::new(AtomicUsize::new(0)),
        };
        let (url, handle) = spawn_mock(state).await;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("194_Camille.zip.part"), b"stale").unwrap();
        let result = downloader()
            .download(
                &url,
                "2026-09-21 09:57:14",
                dir.path(),
                Some("194 Camille.zip"),
                None,
            )
            .await;
        handle.abort();
        assert!(result.success, "{}", result.message);
        assert_eq!(
            std::fs::read(dir.path().join("194_Camille.zip")).unwrap(),
            payload
        );
    }

    #[tokio::test]
    async fn rejects_html_payloads() {
        let state = MockState {
            payload: Arc::new(b"<html>error</html>".to_vec()),
            ignore_range: false,
            status: 200,
            content_type: "text/html",
            force_length: None,
            reject_first_get: false,
            requests: Arc::new(AtomicUsize::new(0)),
        };
        let (url, handle) = spawn_mock(state).await;
        let dir = tempfile::tempdir().unwrap();
        let result = downloader()
            .download(
                &url,
                "2026-09-21 10:00:00",
                dir.path(),
                Some("broken.zip"),
                None,
            )
            .await;
        handle.abort();
        assert!(!result.success);
        assert_eq!(result.error_kind, Some(ErrorKind::InvalidPayload));
        assert!(!dir.path().join("broken.zip").exists());
    }

    #[tokio::test]
    async fn reports_missing_objects_as_not_found() {
        let state = MockState {
            payload: Arc::new(Vec::new()),
            ignore_range: false,
            status: 404,
            content_type: "text/plain",
            force_length: None,
            reject_first_get: false,
            requests: Arc::new(AtomicUsize::new(0)),
        };
        let (url, handle) = spawn_mock(state).await;
        let dir = tempfile::tempdir().unwrap();
        let result = downloader()
            .download(
                &url,
                "2026-09-21 10:00:00",
                dir.path(),
                Some("missing.zip"),
                None,
            )
            .await;
        handle.abort();
        assert!(!result.success);
        assert_eq!(result.error_kind, Some(ErrorKind::NotFound));
        assert_eq!(result.status_code, Some(404));
        assert_eq!(result.attempts, 1);
    }

    #[tokio::test]
    async fn finalizes_download_with_file_and_parent_sync() {
        let payload = zip_bytes(1024);
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("archive.zip.part");
        let target = dir.path().join("archive.zip");
        std::fs::write(&part, &payload).unwrap();
        let (finalized, kind, message) = downloader()
            .finalize_download(
                &part,
                &target,
                "application/zip",
                "https://server.kidpixel.workers.dev/dropbox/a/b/archive.zip",
                Some(payload.len() as u64),
            )
            .await;
        assert!(finalized, "{kind:?}: {message}");
        assert_eq!(std::fs::read(&target).unwrap(), payload);
        assert!(!part.exists());
    }

    #[tokio::test]
    async fn keeps_a_part_file_when_the_size_is_incomplete() {
        let payload = zip_bytes(4096);
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("197_Camille.zip.part");
        let target = dir.path().join("197_Camille.zip");
        std::fs::write(&part, &payload).unwrap();
        let (finalized, kind, message) = downloader()
            .finalize_download(
                &part,
                &target,
                "application/zip",
                "https://server.kidpixel.workers.dev/dropbox/a/b/file",
                Some(payload.len() as u64 + 100),
            )
            .await;
        assert!(!finalized);
        assert_eq!(kind, ErrorKind::Incomplete);
        assert!(message.contains("Incomplete download"));
        assert!(part.exists());
        assert!(!target.exists());
    }

    #[test]
    fn classifies_http_status_codes() {
        assert_eq!(
            classify_status_code(StatusCode::NOT_FOUND),
            ErrorKind::NotFound
        );
        assert_eq!(classify_status_code(StatusCode::GONE), ErrorKind::NotFound);
        assert_eq!(classify_status_code(StatusCode::FORBIDDEN), ErrorKind::Auth);
        assert_eq!(
            classify_status_code(StatusCode::SERVICE_UNAVAILABLE),
            ErrorKind::HttpError
        );
        assert!(looks_like_zip("application/zip", ""));
        assert!(looks_like_zip("", "filename=test.zip"));
        assert!(!looks_like_zip("", ""));
        let _ = HeaderValue::from_static("bytes");
    }
}
