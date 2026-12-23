use crate::error::ConfigError;
use crate::paths::ResolvedPaths;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Configuration typée de l'application Rust.
///
/// Le fichier TOML est volontairement fermé : toute clé inconnue provoque une
/// erreur. Les secrets peuvent être surchargés par l'environnement.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub server: ServerConfig,
    pub paths: PathsConfig,
    pub webhook: WebhookConfig,
    pub download: DownloadConfig,
    pub email_proxy: EmailProxyConfig,
    pub steps: StepsConfig,
    pub retention: RetentionConfig,
    pub hardware: HardwareConfig,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml(&text)
    }

    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        let mut config: Self = toml::from_str(text)?;
        config.apply_env_overrides()?;
        Ok(config)
    }

    /// Répertoire source de STEP1.
    ///
    /// Vide, il reprend `paths.downloads` résolu : `WORKFLOW_PATHS_BASE` isole
    /// ainsi l'ingestion et STEP1 sans réécriture textuelle du TOML. Une
    /// valeur explicite (TOML ou `WORKFLOW_STEP1_SOURCE_DIR`) reste
    /// prioritaire.
    pub fn step1_source_dir(&self) -> PathBuf {
        if self.steps.step1.source_dir.as_os_str().is_empty() {
            self.resolved_paths().downloads
        } else {
            self.resolve_config_path(&self.steps.step1.source_dir)
        }
    }

    /// Racine de résolution des chemins relatifs du TOML : `server.workdir`
    /// quand il est défini, sinon le répertoire courant (chemin vide).
    fn config_root(&self) -> PathBuf {
        let workdir = &self.server.workdir;
        if workdir.as_os_str().is_empty() || workdir == Path::new(".") {
            PathBuf::new()
        } else {
            workdir.clone()
        }
    }

    /// Résout un chemin ou une commande configuré par rapport à
    /// `server.workdir` sans modifier la valeur brute du TOML.
    pub fn resolve_config_path(&self, path: &Path) -> PathBuf {
        if path.is_absolute() || path.as_os_str().is_empty() {
            path.to_path_buf()
        } else {
            let root = self.config_root();
            if root.as_os_str().is_empty() {
                path.to_path_buf()
            } else {
                root.join(path)
            }
        }
    }

    /// Chemins complets partagés par le serveur, la CLI et les étapes.
    ///
    /// Les chemins relatifs sont résolus par rapport à `server.workdir` et
    /// `email_proxy.db` (relatif à `paths.base` quand il est configuré ainsi)
    /// est intégré à l'isolation.
    pub fn resolved_paths(&self) -> ResolvedPaths {
        let mut resolved = self.paths.resolve_from(&self.config_root());
        let configured = &self.email_proxy.db;
        resolved.email_db = if configured.as_os_str().is_empty() {
            resolved.base.join("email_missions.sqlite3")
        } else if configured.is_absolute() {
            configured.clone()
        } else {
            resolved.base.join(configured)
        };
        resolved
    }

    /// Surcharges d'environnement. Les secrets utilisent `WORKFLOW_*` en
    /// priorité, puis les anciens noms pour la période de transition.
    ///
    /// Une valeur non parsable est une erreur : une faute de frappe dans
    /// `launcher.env` ne doit pas être silencieusement ignorée.
    pub fn apply_env_overrides(&mut self) -> Result<(), ConfigError> {
        self.apply_env_lookup(|name| env::var(name).ok())
    }

    pub(crate) fn apply_env_lookup(
        &mut self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<(), ConfigError> {
        if let Some(value) = env_first(&lookup, &["WORKFLOW_SERVER_SECRET_KEY", "FLASK_SECRET_KEY"])
        {
            self.server.secret_key = value;
        }
        if let Some(value) = env_first(
            &lookup,
            &[
                "WORKFLOW_SERVER_WORKER_TOKEN",
                "INTERNAL_WORKER_COMMS_TOKEN",
            ],
        ) {
            self.server.worker_token = value;
        }
        if let Some(value) = env_first(&lookup, &["WORKFLOW_SERVER_PORT"]) {
            self.server.port = parse_env(&value, "WORKFLOW_SERVER_PORT")?;
        }
        if let Some(value) = env_first(&lookup, &["WORKFLOW_SERVER_ALLOW_REMOTE"]) {
            self.server.allow_remote = parse_bool_env(&value, "WORKFLOW_SERVER_ALLOW_REMOTE")?;
        }
        if let Some(value) = env_first(&lookup, &["WORKFLOW_SERVER_REVERSE_PROXY_AUTH"]) {
            self.server.reverse_proxy_auth =
                parse_bool_env(&value, "WORKFLOW_SERVER_REVERSE_PROXY_AUTH")?;
        }
        if let Some(value) = env_first(&lookup, &["WORKFLOW_PATHS_BASE"]) {
            self.paths.base = PathBuf::from(value);
        }
        if let Some(value) = env_first(&lookup, &["WORKFLOW_WEBHOOK_URL", "WEBHOOK_JSON_URL"]) {
            self.webhook.url = value;
        }
        if let Some(value) = env_first(&lookup, &["WORKFLOW_WEBHOOK_ENABLED", "WEBHOOK_ENABLED"]) {
            self.webhook.enabled = parse_bool_env(&value, "WORKFLOW_WEBHOOK_ENABLED")?;
        }
        if let Some(value) = env_first(&lookup, &["WEBHOOK_TIMEOUT"]) {
            self.webhook.timeout_s = parse_env(&value, "WEBHOOK_TIMEOUT")?;
        }
        if let Some(value) = env_first(&lookup, &["WEBHOOK_CACHE_TTL"]) {
            self.webhook.cache_ttl_s = parse_env(&value, "WEBHOOK_CACHE_TTL")?;
        }
        if let Some(value) = env_first(&lookup, &["WEBHOOK_MONITOR_INTERVAL"]) {
            self.webhook.interval_s = parse_env(&value, "WEBHOOK_MONITOR_INTERVAL")?;
        }
        if let Some(value) = env_first(&lookup, &["WEBHOOK_REQUIRE_HISTORY"]) {
            self.webhook.require_history = parse_bool_env(&value, "WEBHOOK_REQUIRE_HISTORY")?;
        }
        if let Some(value) = env_first(&lookup, &["DRY_RUN_DOWNLOADS"]) {
            self.webhook.dry_run = parse_bool_env(&value, "DRY_RUN_DOWNLOADS")?;
        }
        if let Some(value) = env_first(&lookup, &["WORKFLOW_PATHS_DOWNLOADS"]) {
            self.paths.downloads = Some(PathBuf::from(value));
        }
        if let Some(value) = env_first(&lookup, &["WORKFLOW_STEP1_SOURCE_DIR"]) {
            self.steps.step1.source_dir = PathBuf::from(value);
        }
        if let Some(value) = env_first(
            &lookup,
            &["WORKFLOW_EMAIL_PROXY_ENABLED", "EMAIL_PROXY_ENABLED"],
        ) {
            self.email_proxy.enabled = parse_bool_env(&value, "WORKFLOW_EMAIL_PROXY_ENABLED")?;
        }
        if let Some(value) = env_first(&lookup, &["WORKFLOW_EMAIL_PROXY_URL", "EMAIL_PROXY_URL"]) {
            self.email_proxy.url = value;
        }
        if let Some(value) = env_first(&lookup, &["WORKFLOW_EMAIL_PROXY_TIMEOUT_S"]) {
            self.email_proxy.timeout_s = parse_env(&value, "WORKFLOW_EMAIL_PROXY_TIMEOUT_S")?;
        }
        if let Some(value) = env_first(&lookup, &["WORKFLOW_EMAIL_PROXY_INDEX_LIMIT"]) {
            self.email_proxy.index_limit = parse_env(&value, "WORKFLOW_EMAIL_PROXY_INDEX_LIMIT")?;
        }
        if let Some(value) = env_first(&lookup, &["WORKFLOW_EMAIL_PROXY_DB"]) {
            self.email_proxy.db = PathBuf::from(value);
        }
        if let Some(value) = env_first(&lookup, &["DOWNLOAD_CONNECT_TIMEOUT_S"]) {
            self.download.connect_timeout_s = parse_env(&value, "DOWNLOAD_CONNECT_TIMEOUT_S")?;
        }
        if let Some(value) = env_first(&lookup, &["DOWNLOAD_CHUNK_TIMEOUT_S"]) {
            self.download.chunk_timeout_s = parse_env(&value, "DOWNLOAD_CHUNK_TIMEOUT_S")?;
        }
        if let Some(value) = env_first(&lookup, &["DOWNLOAD_PROBE_TIMEOUT_S"]) {
            self.download.probe_timeout_s = parse_env(&value, "DOWNLOAD_PROBE_TIMEOUT_S")?;
        }
        if let Some(value) = env_first(&lookup, &["DOWNLOAD_MAX_ATTEMPTS"]) {
            self.download.max_attempts = parse_env(&value, "DOWNLOAD_MAX_ATTEMPTS")?;
        }
        if let Some(value) = env_first(&lookup, &["DOWNLOAD_RETRY_BACKOFF_S"]) {
            self.download.backoff_s = parse_env(&value, "DOWNLOAD_RETRY_BACKOFF_S")?;
        }
        if let Some(value) = env_first(&lookup, &["DOWNLOAD_PROGRESS_MIN_INTERVAL_S"]) {
            self.download.progress_min_interval_s =
                parse_env(&value, "DOWNLOAD_PROGRESS_MIN_INTERVAL_S")?;
        }
        if let Some(value) = env_first(&lookup, &["DOWNLOAD_MIN_ZIP_SIZE_BYTES"]) {
            self.download.min_zip_bytes = parse_env(&value, "DOWNLOAD_MIN_ZIP_SIZE_BYTES")?;
        }
        if let Some(value) = env_first(&lookup, &["DOWNLOAD_VALIDATE_ZIP"]) {
            self.download.validate_zip = parse_bool_env(&value, "DOWNLOAD_VALIDATE_ZIP")?;
        }
        if let Some(value) = env_first(&lookup, &["DOWNLOAD_COOLDOWN_MAX_S"]) {
            self.download.cooldown_max_s = parse_env(&value, "DOWNLOAD_COOLDOWN_MAX_S")?;
        }
        if let Some(value) = env_first(&lookup, &["DOWNLOAD_MAX_CONCURRENT"]) {
            self.download.max_concurrent = parse_env(&value, "DOWNLOAD_MAX_CONCURRENT")?;
        }
        if let Some(value) = env_first(&lookup, &["DOWNLOAD_MAX_DOWNLOAD_BYTES"]) {
            self.download.max_download_bytes = parse_env(&value, "DOWNLOAD_MAX_DOWNLOAD_BYTES")?;
        }
        Ok(())
    }

    /// Validation utilisable par la CLI, sans exiger les secrets du serveur.
    pub fn validate_common(&self) -> Result<(), ConfigError> {
        if self.server.port < 1024 {
            return Err(ConfigError::Invalid(
                "server.port doit être supérieur ou égal à 1024".into(),
            ));
        }
        if self.steps.default_timeout_s == 0 {
            return Err(ConfigError::Invalid(
                "steps.default_timeout_s doit être strictement positif".into(),
            ));
        }
        if self.email_proxy.enabled && self.email_proxy.url.trim().is_empty() {
            return Err(ConfigError::Invalid(
                "email_proxy.url ne peut pas être vide lorsque email_proxy.enabled = true".into(),
            ));
        }
        if self.email_proxy.timeout_s == 0 || self.email_proxy.index_limit == 0 {
            return Err(ConfigError::Invalid(
                "email_proxy.timeout_s et email_proxy.index_limit doivent être > 0".into(),
            ));
        }
        if let Some(overlays) = self
            .paths
            .mission_overlays
            .as_ref()
            .filter(|path| !path.as_os_str().is_empty())
        {
            let overlays = self.resolve_config_path(overlays);
            if !overlays.is_dir() {
                return Err(ConfigError::Invalid(format!(
                    "paths.mission_overlays est configuré mais le répertoire est introuvable: {}",
                    overlays.display()
                )));
            }
        }
        if !(0.0..=60.0).contains(&self.steps.step8.post.mission_end_card_max_s) {
            return Err(ConfigError::Invalid(
                "steps.step8.post.mission_end_card_max_s doit être dans [0, 60]".into(),
            ));
        }
        if self.steps.step1.fps == 0 {
            return Err(ConfigError::Invalid(
                "steps.step1.fps doit être strictement positif".into(),
            ));
        }
        if self.steps.step1.gpu_workers == 0 || self.steps.step1.timeout_s == 0 {
            return Err(ConfigError::Invalid(
                "steps.step1.gpu_workers et steps.step1.timeout_s doivent être > 0".into(),
            ));
        }
        if self.steps.step1.crf > 51 {
            return Err(ConfigError::Invalid(
                "steps.step1.crf doit être dans [0, 51]".into(),
            ));
        }
        if !(0.0..=1.0).contains(&self.steps.step2.threshold) {
            return Err(ConfigError::Invalid(
                "steps.step2.threshold doit être dans [0, 1]".into(),
            ));
        }
        if self.steps.step2.batch_size == 0
            || self.steps.step2.window == 0
            || self.steps.step2.stride == 0
            || self.steps.step2.padding * 2 >= self.steps.step2.window
        {
            return Err(ConfigError::Invalid(
                "steps.step2: batch_size, window et stride doivent être > 0 et padding*2 < window"
                    .into(),
            ));
        }
        if !matches!(self.steps.step2.device.as_str(), "cuda" | "cpu") {
            return Err(ConfigError::Invalid(
                "steps.step2.device doit être cuda ou cpu".into(),
            ));
        }
        if !matches!(self.steps.step3.device.as_str(), "tpu" | "coral" | "cpu") {
            return Err(ConfigError::Invalid(
                "steps.step3.device doit être tpu ou cpu".into(),
            ));
        }
        if !(0.0..=1.0).contains(&self.steps.step3.vad_threshold) {
            return Err(ConfigError::Invalid(
                "steps.step3.vad_threshold doit être dans [0, 1]".into(),
            ));
        }
        if !(0.0..1.0).contains(&self.steps.step3.hop_overlap) {
            return Err(ConfigError::Invalid(
                "steps.step3.hop_overlap doit être dans [0, 1[".into(),
            ));
        }
        if self.steps.step3.median_filter_size == 0
            || self.steps.step3.embedding_stride == 0
            || self.steps.step3.adaptive_threshold == 0
            || self.steps.step3.ecapa_batch_size == 0
        {
            return Err(ConfigError::Invalid(
                "steps.step3: les tailles et seuils doivent être > 0".into(),
            ));
        }
        if !(0.0..=1.0).contains(&self.steps.step3.clustering_threshold) {
            return Err(ConfigError::Invalid(
                "steps.step3.clustering_threshold doit être dans [0, 1]".into(),
            ));
        }
        if self.steps.step3.hangover_sec < 0.0 || self.steps.step3.min_speaker_speech_duration < 0.0
        {
            return Err(ConfigError::Invalid(
                "steps.step3.hangover_sec et min_speaker_speech_duration doivent être positifs"
                    .into(),
            ));
        }
        if self.steps.step1.max_extracted_bytes == 0 || self.steps.step1.max_compression_ratio == 0
        {
            return Err(ConfigError::Invalid(
                "steps.step1: max_extracted_bytes et max_compression_ratio doivent être > 0".into(),
            ));
        }
        if self.steps.step7.timeout_s == 0 {
            return Err(ConfigError::Invalid(
                "steps.step7.timeout_s doit être strictement positif".into(),
            ));
        }
        if !matches!(
            self.steps.step4.device.to_ascii_lowercase().as_str(),
            "tpu" | "coral" | "cpu" | "xnnpack"
        ) {
            return Err(ConfigError::Invalid(
                "steps.step4.device doit être tpu ou cpu".into(),
            ));
        }
        if self.steps.step4.object_min_missing == 0 || self.steps.step4.face_reset_frames == 0 {
            return Err(ConfigError::Invalid(
                "steps.step4.object_min_missing et face_reset_frames doivent être > 0".into(),
            ));
        }
        if !(0.0..=1.0).contains(&self.steps.step4.object_score_threshold) {
            return Err(ConfigError::Invalid(
                "steps.step4.object_score_threshold doit être dans [0, 1]".into(),
            ));
        }
        if self.steps.step4.object_max == 0 {
            return Err(ConfigError::Invalid(
                "steps.step4.object_max doit être strictement positif".into(),
            ));
        }
        let profile = self.steps.step4.blendshapes_profile.to_ascii_lowercase();
        if !matches!(
            profile.as_str(),
            "full"
                | "all"
                | ""
                | "none"
                | "off"
                | "0"
                | "false"
                | "no"
                | "mouth"
                | "mediapipe"
                | "custom"
        ) {
            return Err(ConfigError::Invalid(
                "steps.step4.blendshapes_profile invalide".into(),
            ));
        }
        if !(0.0..=1.0).contains(&self.steps.step4.jaw_open_threshold) {
            return Err(ConfigError::Invalid(
                "steps.step4.jaw_open_threshold doit être dans [0, 1]".into(),
            ));
        }
        if (self.steps.step4.decode_width == 0) != (self.steps.step4.decode_height == 0) {
            return Err(ConfigError::Invalid(
                "steps.step4.decode_width et decode_height doivent être tous deux 0 ou > 0".into(),
            ));
        }
        if !self.steps.step6.confidence_weight.is_finite()
            || !(0.0..=1.0).contains(&self.steps.step6.confidence_weight)
        {
            return Err(ConfigError::Invalid(
                "steps.step6.confidence_weight doit être fini et dans [0, 1]".into(),
            ));
        }
        if self.webhook.enabled && self.webhook.url.trim().is_empty() {
            return Err(ConfigError::Invalid(
                "webhook.url est vide alors que webhook.enabled = true".into(),
            ));
        }
        if self.webhook.timeout_s == 0 || self.webhook.interval_s == 0 {
            return Err(ConfigError::Invalid(
                "webhook.timeout_s et webhook.interval_s doivent être > 0".into(),
            ));
        }
        if self.download.connect_timeout_s == 0
            || self.download.chunk_timeout_s == 0
            || self.download.probe_timeout_s == 0
            || self.download.max_attempts == 0
            || self.download.max_concurrent == 0
            || self.download.min_zip_bytes == 0
            || self.download.max_download_bytes == 0
        {
            return Err(ConfigError::Invalid(
                "download: timeouts, tentatives, concurrence et tailles ZIP/téléchargement doivent être > 0".into(),
            ));
        }
        if self.download.backoff_s < 0.0 || self.download.progress_min_interval_s < 0.0 {
            return Err(ConfigError::Invalid(
                "download.backoff_s et download.progress_min_interval_s doivent être positifs"
                    .into(),
            ));
        }
        let post = &self.steps.step8.post;
        for (index, prefix) in post.template_prefixes.iter().enumerate() {
            if prefix.trim().is_empty() {
                return Err(ConfigError::Invalid(
                    "steps.step8.post.template_prefixes ne peut pas contenir de préfixe vide"
                        .into(),
                ));
            }
            let overlaps_other = post
                .template_prefixes
                .iter()
                .skip(index + 1)
                .any(|other| prefixes_overlap(prefix, other));
            if overlaps_other {
                return Err(ConfigError::Invalid(format!(
                    "steps.step8.post: préfixe de template '{prefix}' ambigu (chevauchement)"
                )));
            }
        }
        for (index, prefix) in post.archive_only_prefixes.iter().enumerate() {
            if prefix.trim().is_empty() {
                return Err(ConfigError::Invalid(
                    "steps.step8.post.archive_only_prefixes ne peut pas contenir de préfixe vide"
                        .into(),
                ));
            }
            let overlaps_template = post
                .template_prefixes
                .iter()
                .any(|template| prefixes_overlap(prefix, template));
            let overlaps_other = post
                .archive_only_prefixes
                .iter()
                .skip(index + 1)
                .any(|other| prefixes_overlap(prefix, other));
            if overlaps_template || overlaps_other {
                return Err(ConfigError::Invalid(format!(
                    "steps.step8.post: préfixe archive-only '{prefix}' ambigu (chevauchement)"
                )));
            }
        }
        if !matches!(
            post.a2_logo_detector_device
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "cuda" | "gpu" | "cpu"
        ) {
            return Err(ConfigError::Invalid(
                "steps.step8.post.a2_logo_detector_device doit être cuda ou cpu".into(),
            ));
        }
        if !matches!(post.a2_logo_detector_size, 416 | 640) {
            return Err(ConfigError::Invalid(
                "steps.step8.post.a2_logo_detector_size doit être 416 ou 640".into(),
            ));
        }
        if !(0.0..=1.0).contains(&post.a2_logo_detector_conf)
            || !(0.0..=1.0).contains(&post.a2_logo_detector_iou)
            || !(0.0..=1.0).contains(&post.a2_logo_detector_min_persistence)
        {
            return Err(ConfigError::Invalid(
                "steps.step8.post: seuils du détecteur de logos hors [0, 1]".into(),
            ));
        }
        if !matches!(
            post.a2_logo_detector_roi
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "full" | "frame" | "bottom" | "lower" | "bottom_left" | "bottom-left" | "corner"
        ) {
            return Err(ConfigError::Invalid(
                "steps.step8.post.a2_logo_detector_roi doit être full, bottom ou bottom_left"
                    .into(),
            ));
        }
        if post.a2_logo_detector && post.a2_logo_detector_model.as_os_str().is_empty() {
            return Err(ConfigError::Invalid(
                "steps.step8.post.a2_logo_detector_model est vide".into(),
            ));
        }
        if !matches!(
            post.a2_ocr_device.trim().to_ascii_lowercase().as_str(),
            "cpu" | "cuda" | "gpu"
        ) {
            return Err(ConfigError::Invalid(
                "steps.step8.post.a2_ocr_device doit être cpu ou cuda".into(),
            ));
        }
        if !post.a1_margin.is_finite() || post.a1_margin < 1.0 {
            return Err(ConfigError::Invalid(
                "steps.step8.post.a1_margin doit être fini et supérieur ou égal à 1".into(),
            ));
        }
        if !post.a2_margin.is_finite() || post.a2_margin < 1.0 {
            return Err(ConfigError::Invalid(
                "steps.step8.post.a2_margin doit être fini et supérieur ou égal à 1".into(),
            ));
        }
        if post.a2_ocr_threads == 0 {
            return Err(ConfigError::Invalid(
                "steps.step8.post.a2_ocr_threads doit être strictement positif".into(),
            ));
        }
        if post.workers == 0 {
            return Err(ConfigError::Invalid(
                "steps.step8.post.workers doit être strictement positif".into(),
            ));
        }
        if post.project_concurrency == 0 {
            return Err(ConfigError::Invalid(
                "steps.step8.post.project_concurrency doit être strictement positif".into(),
            ));
        }
        // `a2_band_threads == 0` laisse ffmpeg choisir (défaut historique).
        Ok(())
    }

    /// Validation complète du serveur, secrets compris.
    pub fn validate_server(&self) -> Result<(), ConfigError> {
        self.validate_common()?;
        if self.server.workflow_cli.as_os_str().is_empty() {
            return Err(ConfigError::Invalid(
                "server.workflow_cli ne peut pas être vide".into(),
            ));
        }
        if self.server.workdir.as_os_str().is_empty() {
            return Err(ConfigError::Invalid(
                "server.workdir ne peut pas être vide".into(),
            ));
        }
        if self.server.max_step_log_bytes < 1024 {
            return Err(ConfigError::Invalid(
                "server.max_step_log_bytes doit être supérieur ou égal à 1024".into(),
            ));
        }
        if !is_loopback_host(&self.server.host) && !self.server.allow_remote {
            return Err(ConfigError::Invalid(format!(
                "server.host ({}) n'est pas une adresse loopback; définir server.allow_remote = true pour exposer le serveur",
                self.server.host
            )));
        }
        if self.server.allow_remote && !self.server.reverse_proxy_auth {
            // Le serveur n'implémente pas de session authentifiée : une
            // exposition hors loopback n'est acceptée que derrière un reverse
            // proxy authentifiant, attesté explicitement par l'opérateur.
            return Err(ConfigError::Invalid(
                "server.allow_remote = true exige server.reverse_proxy_auth = true (reverse proxy authentifiant obligatoire)"
                    .into(),
            ));
        }
        let token = self.server.worker_token.trim();
        if token.is_empty() || token == "dev-internal-worker-token" || token.starts_with("dev-") {
            return Err(ConfigError::Invalid(
                "server.worker_token est vide, par défaut, ou préfixé dev-".into(),
            ));
        }
        Ok(())
    }
}

fn is_loopback_host(host: &str) -> bool {
    let host = host.trim();
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::IpAddr>()
        .map(|address| address.is_loopback())
        .unwrap_or(false)
}

fn env_first(lookup: &impl Fn(&str) -> Option<String>, names: &[&str]) -> Option<String> {
    for name in names {
        if let Some(value) = lookup(name) {
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}

fn parse_env<T>(value: &str, name: &str) -> Result<T, ConfigError>
where
    T: std::str::FromStr,
{
    value
        .parse()
        .map_err(|_| ConfigError::Invalid(format!("{name}={value:?} n'est pas une valeur valide")))
}

fn parse_bool_env(value: &str, name: &str) -> Result<bool, ConfigError> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(ConfigError::Invalid(format!(
            "{name}={value:?} n'est pas un booléen valide"
        ))),
    }
}

/// Deux préfixes se chevauchent si l'un préfixe l'autre : un même nom
/// relèverait alors de deux familles de bypass.
fn prefixes_overlap(left: &str, right: &str) -> bool {
    !left.trim().is_empty()
        && !right.trim().is_empty()
        && (left == right || left.starts_with(right) || right.starts_with(left))
}

/// Accepte la liste `template_prefixes` et l'ancien champ scalaire
/// `template_prefix`, conservé en alias pour les configurations existantes.
fn deserialize_template_prefixes<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Prefixes {
        One(String),
        Many(Vec<String>),
    }

    match Prefixes::deserialize(deserializer)? {
        Prefixes::One(prefix) => Ok(vec![prefix]),
        Prefixes::Many(prefixes) => Ok(prefixes),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    /// Autorise explicitement une écoute non-loopback. Sans ce flag, le
    /// serveur refuse de démarrer hors loopback.
    pub allow_remote: bool,
    /// Atteste qu'un reverse proxy authentifiant protège toutes les routes.
    /// Obligatoire avec `allow_remote = true` ; le serveur n'implémente pas
    /// lui-même de session authentifiée.
    pub reverse_proxy_auth: bool,
    /// Conservé pour compatibilité avec `launcher.env` ; aucune session
    /// signée ne l'utilise encore côté Rust et la validation ne le contrôle
    /// plus.
    pub secret_key: String,
    pub worker_token: String,
    /// Âge minimal des fichiers orphelins purgés au démarrage. 0 désactive.
    pub orphan_max_age_hours: u64,
    /// Binaire `workflow-cli` utilisé pour exécuter les étapes dans un
    /// processus isolé. Un chemin relatif est résolu depuis `workdir`.
    pub workflow_cli: PathBuf,
    /// Répertoire de travail du serveur et des sous-processus.
    pub workdir: PathBuf,
    /// Racine des fichiers statiques servis sous `/static`.
    pub frontend_dir: PathBuf,
    /// Gabarit HTML de la page principale.
    pub template: PathBuf,
    /// Répertoire des sons du panneau.
    pub sound_design_dir: PathBuf,
    /// Taille maximale d'un journal d'étape avant rotation.
    pub max_step_log_bytes: u64,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 5019,
            allow_remote: false,
            reverse_proxy_auth: false,
            secret_key: String::new(),
            worker_token: String::new(),
            orphan_max_age_hours: 24,
            workflow_cli: PathBuf::from("target/release/workflow-cli"),
            workdir: PathBuf::from("."),
            frontend_dir: PathBuf::from("assets/web/static"),
            template: PathBuf::from("assets/web/templates/index_new.html"),
            sound_design_dir: PathBuf::from("assets/web/sound-design"),
            max_step_log_bytes: 5 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PathsConfig {
    pub base: PathBuf,
    pub models: PathBuf,
    /// Banque centrale de repli pour les overlays de mission A7.
    /// Vide : aucun repli, seuls les assets de `<projet>/docs` sont utilisés.
    pub mission_overlays: Option<PathBuf>,
    pub projects: Option<PathBuf>,
    pub archives: Option<PathBuf>,
    pub logs: Option<PathBuf>,
    pub downloads: Option<PathBuf>,
    pub cache_root: PathBuf,
    pub history_db: Option<PathBuf>,
    pub history_group: String,
    pub finalized: PathBuf,
    pub finalized_fallback: Option<PathBuf>,
}

impl Default for PathsConfig {
    fn default() -> Self {
        Self {
            base: PathBuf::from("."),
            models: PathBuf::from("assets/models"),
            mission_overlays: None,
            projects: None,
            archives: None,
            logs: None,
            downloads: None,
            cache_root: PathBuf::from("/mnt/cache"),
            history_db: None,
            history_group: "wfgroup".into(),
            finalized: PathBuf::from("/mnt/cache"),
            finalized_fallback: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebhookConfig {
    /// Démarre le moniteur d'ingestion. Désactivé par défaut : une base vide
    /// ferait télécharger tout l'historique du webhook.
    pub enabled: bool,
    /// Refuse de démarrer le moniteur si `download_history` est vide.
    pub require_history: bool,
    pub url: String,
    pub timeout_s: u64,
    pub cache_ttl_s: u64,
    pub interval_s: u64,
    /// Simule les téléchargements et n'écrit que l'historique (tests/CI).
    pub dry_run: bool,
}

impl Default for WebhookConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            require_history: true,
            url: String::new(),
            timeout_s: 10,
            cache_ttl_s: 60,
            interval_s: 15,
            dry_run: false,
        }
    }
}

/// Accès en lecture au proxy d'emails de missions (`email_proxy.php`).
///
/// Désactivé par défaut : sans flag, aucune requête réseau n'est émise et le
/// pipeline reste strictement identique. Le cache SQLite est dédié
/// (`email_missions.sqlite3`) et n'écrit jamais dans `download_history`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EmailProxyConfig {
    /// Active la résolution réseau et le cache des missions.
    pub enabled: bool,
    pub url: String,
    pub timeout_s: u64,
    /// Durée de validité du cache avant reevaluation de l'index.
    pub cache_ttl_s: u64,
    /// Nombre de missions demandées à l'index (buffer serveur : 200).
    pub index_limit: usize,
    /// Base SQLite dédiée. Vide : `<paths.base>/email_missions.sqlite3`.
    pub db: PathBuf,
    /// Purge les missions absentes de l'index depuis N jours (0 désactive).
    pub retention_days: u64,
    /// Exige un expéditeur `@media-solution.fr` (garde-fou de parsing).
    pub require_media_solution: bool,
}

impl Default for EmailProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            url: "https://webhook.kidpixel.fr/email_proxy.php".into(),
            timeout_s: 5,
            cache_ttl_s: 300,
            index_limit: 50,
            db: PathBuf::new(),
            retention_days: 90,
            require_media_solution: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DownloadConfig {
    /// Autorise les adresses privées/loopback. Réservé aux tests locaux et
    /// aux déploiements internes explicites ; false en production.
    pub allow_private_hosts: bool,
    pub connect_timeout_s: u64,
    pub chunk_timeout_s: u64,
    pub probe_timeout_s: u64,
    pub max_attempts: u32,
    pub backoff_s: f64,
    pub progress_min_interval_s: f64,
    pub min_zip_bytes: u64,
    pub validate_zip: bool,
    pub cooldown_max_s: u64,
    /// Téléchargements simultanés. Python lançait un thread par lien sans
    /// limite ; le port borne la pression disque/réseau (D-020).
    pub max_concurrent: usize,
    /// Plafond d'octets d'un téléchargement, garde-fou anti-saturation disque.
    pub max_download_bytes: u64,
}

impl Default for DownloadConfig {
    fn default() -> Self {
        Self {
            allow_private_hosts: false,
            connect_timeout_s: 15,
            chunk_timeout_s: 60,
            probe_timeout_s: 10,
            max_attempts: 3,
            backoff_s: 1.0,
            progress_min_interval_s: 1.0,
            min_zip_bytes: 1_000_000,
            validate_zip: true,
            cooldown_max_s: 3_600,
            max_concurrent: 4,
            max_download_bytes: 32 * 1024 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StepsConfig {
    pub filter: FilterConfig,
    pub default_timeout_s: u64,
    pub step1: Step1Config,
    pub step2: Step2Config,
    pub step3: Step3Config,
    pub step4: Step4Config,
    pub step5: Step5Config,
    pub step6: Step6Config,
    pub step7: Step7Config,
    pub step8: Step8Config,
}

impl Default for StepsConfig {
    fn default() -> Self {
        Self {
            filter: FilterConfig::default(),
            default_timeout_s: 1_800,
            step1: Step1Config::default(),
            step2: Step2Config::default(),
            step3: Step3Config::default(),
            step4: Step4Config::default(),
            step5: Step5Config::default(),
            step6: Step6Config::default(),
            step7: Step7Config::default(),
            step8: Step8Config::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FilterConfig {
    pub keyword: String,
    pub docs_subfolder: String,
}

impl Default for FilterConfig {
    fn default() -> Self {
        Self {
            keyword: "Camille".into(),
            docs_subfolder: "docs".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Step1Config {
    /// Répertoire des archives à extraire (aucun parcours récursif).
    /// Vide : `paths.downloads` résolu (voir `Config::step1_source_dir`).
    pub source_dir: PathBuf,
    pub skip_preserved_mov: bool,
    pub preserved_mov_names: Vec<String>,
    pub normalize: bool,
    pub fps: u32,
    pub use_gpu: bool,
    pub crf: u32,
    pub gpu_workers: u32,
    /// Supprime l'archive source après extraction réussie.
    pub delete_archive: bool,
    /// Délai maximal du sous-processus STEP1 (extraction + normalisation).
    pub timeout_s: u64,
    /// Budget cumulé de décompression par archive (anti zip bomb).
    pub max_extracted_bytes: u64,
    /// Ratio maximal taille décompressée / taille compressée par membre.
    pub max_compression_ratio: u64,
}

impl Default for Step1Config {
    fn default() -> Self {
        Self {
            source_dir: PathBuf::new(),
            skip_preserved_mov: true,
            preserved_mov_names: Vec::new(),
            normalize: true,
            fps: 25,
            use_gpu: true,
            crf: 28,
            gpu_workers: 3,
            delete_archive: true,
            timeout_s: 14_400,
            max_extracted_bytes: 100 * 1024 * 1024 * 1024,
            max_compression_ratio: 200,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Step2Config {
    pub cudnn_algo_search: bool,
    pub batch_size: u32,
    pub window: u32,
    pub stride: u32,
    pub padding: u32,
    pub threshold: f64,
    /// `cuda` (nominal) ou `cpu` (tests et dépannage).
    pub device: String,
    /// Chemin relatif à `paths.models`.
    pub model: PathBuf,
    /// Bibliothèque ONNX Runtime à charger dynamiquement. Vide : nom système.
    pub onnxruntime: Option<PathBuf>,
    /// Répertoires CUDA/cuDNN à ajouter à `LD_LIBRARY_PATH`.
    pub cuda_lib_dirs: Vec<PathBuf>,
    /// Ajoute automatiquement les répertoires `nvidia/*/lib` voisins de
    /// `onnxruntime` dans un site-packages Python.
    pub auto_cuda_libs: bool,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub ffmpeg_threads: u32,
    pub use_tf32: bool,
}

impl Default for Step2Config {
    fn default() -> Self {
        Self {
            cudnn_algo_search: true,
            batch_size: 8,
            window: 100,
            stride: 50,
            padding: 25,
            threshold: 0.5,
            device: "cuda".into(),
            model: PathBuf::from("step2/transnetv2.onnx"),
            onnxruntime: None,
            cuda_lib_dirs: Vec::new(),
            auto_cuda_libs: true,
            ffmpeg: PathBuf::from("ffmpeg"),
            ffprobe: PathBuf::from("ffprobe"),
            ffmpeg_threads: 0,
            use_tf32: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Step3Config {
    pub enabled: bool,
    pub yamnet_split: bool,
    pub require_edgetpu: bool,
    /// `tpu` (nominal) ou `cpu` (tests explicites uniquement).
    pub device: String,
    pub embedding_stride: u32,
    pub adaptive_stride: bool,
    /// Nombre de fenêtres de parole à partir duquel le stride adaptatif vaut 2.
    pub adaptive_threshold: u32,
    /// Modèle YAMNet Split compilé pour l'Edge TPU.
    pub yamnet: PathBuf,
    /// Modèle YAMNet Split quantifié, utilisé uniquement par `device = "cpu"`.
    pub yamnet_fallback: PathBuf,
    /// Matrice mel YAMNet (257, 64) au format NPY.
    pub mel_matrix: PathBuf,
    /// ECAPA-TDNN float32 exécuté sur CPU via ONNX Runtime.
    pub ecapa: PathBuf,
    pub tflite: PathBuf,
    pub edgetpu: PathBuf,
    /// Bibliothèque ONNX Runtime à charger dynamiquement. Vide : nom système.
    pub onnxruntime: Option<PathBuf>,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub ffmpeg_threads: u32,
    pub cpu_threads: u32,
    pub vad_threshold: f64,
    pub hop_overlap: f64,
    pub median_filter_size: u32,
    pub hangover_sec: f64,
    pub clustering_threshold: f64,
    pub min_speaker_speech_duration: f64,
    pub ecapa_batch_size: u32,
}

impl Default for Step3Config {
    fn default() -> Self {
        Self {
            enabled: true,
            yamnet_split: true,
            require_edgetpu: true,
            device: "tpu".into(),
            embedding_stride: 1,
            adaptive_stride: false,
            adaptive_threshold: 500,
            yamnet: PathBuf::from("step3/yamnet_split_edgetpu_compiled.tflite"),
            yamnet_fallback: PathBuf::from("step3/yamnet_split_quantized.tflite"),
            mel_matrix: PathBuf::from("step3/yamnet_mel_matrix.npy"),
            ecapa: PathBuf::from("step3/ecapa_tdnn_speaker_float.onnx"),
            tflite: PathBuf::from("vendor/libtensorflowlite_c.so"),
            edgetpu: PathBuf::from("/usr/lib/x86_64-linux-gnu/libedgetpu.so.1"),
            onnxruntime: None,
            ffmpeg: PathBuf::from("ffmpeg"),
            ffprobe: PathBuf::from("ffprobe"),
            ffmpeg_threads: 0,
            cpu_threads: 1,
            vad_threshold: 0.2,
            hop_overlap: 0.5,
            median_filter_size: 5,
            hangover_sec: 1.0,
            clustering_threshold: 0.32,
            min_speaker_speech_duration: 7.0,
            ecapa_batch_size: 32,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Step4Config {
    pub enabled: bool,
    /// `tpu` (nominal) ou `cpu` (tests/dépannage, même chemin de code).
    pub device: String,
    /// Utilise la paire BlazeFace/FaceMesh co-compilée pour partager la SRAM.
    pub cocompiled: bool,
    pub tflite: PathBuf,
    pub edgetpu: PathBuf,
    pub blazeface: PathBuf,
    pub facemesh: PathBuf,
    pub blendshapes: PathBuf,
    pub object_detector: String,
    pub object_detector_path: PathBuf,
    pub blazeface_cpu: PathBuf,
    pub facemesh_cpu: PathBuf,
    pub object_detector_cpu: PathBuf,
    pub object_detection: bool,
    pub object_min_missing: u32,
    pub face_reset_frames: u32,
    pub object_score_threshold: f64,
    pub object_max: u32,
    pub fast: bool,
    pub cpu_threads: u32,
    pub blendshapes_profile: String,
    pub blendshapes_export: Vec<String>,
    pub blendshapes_include_tongue: bool,
    /// Conservé pour compatibilité avec les anciens TOML ; le chemin TPU
    /// calcule les blendshapes à chaque frame, comme le script Python.
    pub blendshapes_throttle: u32,
    pub voluminous_exports: bool,
    pub test_cpu_workers: u32,
    pub jaw_open_threshold: f64,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    /// Largeur de décodage ; 0 conserve la résolution source.
    pub decode_width: u32,
    /// Hauteur de décodage ; 0 conserve la résolution source.
    pub decode_height: u32,
}

impl Default for Step4Config {
    fn default() -> Self {
        Self {
            enabled: true,
            device: "tpu".into(),
            cocompiled: true,
            tflite: PathBuf::from("vendor/libtensorflowlite_c.so"),
            edgetpu: PathBuf::from("/usr/lib/x86_64-linux-gnu/libedgetpu.so.1"),
            blazeface: PathBuf::from("step4/blazeface_front_quantized_edgetpu.tflite"),
            facemesh: PathBuf::from("step4/facemesh_quantized_edgetpu.tflite"),
            blendshapes: PathBuf::from("step4/face_blendshapes.tflite"),
            object_detector: "detect_edgetpu".into(),
            object_detector_path: PathBuf::from("step4/detect_edgetpu.tflite"),
            blazeface_cpu: PathBuf::from("step4/blazeface_front_quantized.tflite"),
            facemesh_cpu: PathBuf::from("step4/facemesh_quantized.tflite"),
            object_detector_cpu: PathBuf::from("step4/detect.tflite"),
            object_detection: true,
            object_min_missing: 25,
            face_reset_frames: 1,
            object_score_threshold: 0.3,
            object_max: 5,
            fast: true,
            cpu_threads: 1,
            blendshapes_profile: "full".into(),
            blendshapes_export: vec!["jawOpen".into()],
            blendshapes_include_tongue: false,
            blendshapes_throttle: 2,
            voluminous_exports: false,
            test_cpu_workers: 1,
            jaw_open_threshold: 0.08,
            ffmpeg: PathBuf::from("ffmpeg"),
            ffprobe: PathBuf::from("ffprobe"),
            decode_width: 0,
            decode_height: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Step5Config {
    pub tracking_analytics: bool,
    pub expression_summary: bool,
    pub expression_keys: Vec<String>,
}

impl Default for Step5Config {
    fn default() -> Self {
        Self {
            tracking_analytics: true,
            expression_summary: false,
            expression_keys: vec!["jawOpen".into()],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Step6Config {
    pub spread_threshold: u32,
    pub enable_confidence_weighting: bool,
    pub confidence_weight: f64,
    pub label_high_spread: u32,
    pub label_stable: u32,
    pub label_fallback_center: u32,
}

impl Default for Step6Config {
    fn default() -> Self {
        Self {
            spread_threshold: 200,
            enable_confidence_weighting: true,
            confidence_weight: 0.35,
            label_high_spread: 12,
            label_stable: 3,
            label_fallback_center: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Step7Config {
    pub cleanup_threshold_hours: f64,
    pub mode: String,
    pub restore_archives: bool,
    pub delete_source: bool,
    pub timeout_s: u64,
}

impl Default for Step7Config {
    fn default() -> Self {
        Self {
            cleanup_threshold_hours: 48.0,
            mode: "lenient".into(),
            restore_archives: false,
            delete_source: true,
            timeout_s: 14_400,
        }
    }
}

/// Prior A2 attaché à une émission (programme), indexé par nom normalisé.
///
/// Le prior ne remplace jamais la géométrie : il ne peut que rétrograder un
/// `apply` en revue (`review_only`) ou promouvoir une revue de bandeau déjà
/// confirmée par OCR et proche de la cible 200 % (`review_banner_apply`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct A2EmissionPriorConfig {
    /// Toute promotion A2 de cette émission repasse en revue.
    pub review_only: bool,
    /// Une revue de bandeau confirmée par OCR, à ±8 pts de 200 %, devient apply.
    pub review_banner_apply: bool,
}

/// Post-traitement déterministe A5/A6/A7 après STEP8.
///
/// Le projet brut n'est jamais modifié : un second `.ecproj` suffixé
/// (`_assist` par défaut) est publié, même lorsqu'aucune décision n'est
/// applicable. Les artefacts vont sous `<docs>/<artifacts_subfolder>/`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PostConfig {
    pub enabled: bool,
    /// Bypass direct des vidéos du template (STEP2 à STEP6 sautés ; STEP7
    /// synthétise le CSV mono-segment et STEP8 construit le brut).
    pub direct: bool,
    pub suffix: String,
    pub projects_subfolder: String,
    pub artifacts_subfolder: String,
    /// Préfixes du template SDM : A6 et bypass direct acceptent plusieurs
    /// nommages (`M6 - SDM - `, `SDM - `). `template_prefix` reste accepté en
    /// alias scalaire pour les configurations existantes.
    #[serde(
        default,
        alias = "template_prefix",
        deserialize_with = "deserialize_template_prefixes"
    )]
    pub template_prefixes: Vec<String>,
    /// Préfixes des vidéos qui ne produisent aucun `.ecproj` : STEP2 à STEP6
    /// sont sautés et STEP7 n'archive que le CSV de scènes.
    pub archive_only_prefixes: Vec<String>,
    /// Déclenche le template SDM par mission email quand la vidéo ne porte
    /// aucun préfixe : une mission unique du lot doit demander exclusivement
    /// `sdm.png` (D-080). Désactivé par défaut.
    pub mission_template: bool,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    /// Marge de sécurité A1 (D-056) : 1,015, plage recommandée 1,01–1,02.
    pub a1_margin: f64,
    /// Diffère A1 en `review` lorsqu'un candidat A3 fort est détecté
    /// (R2, validation sur copies). Désactivé par défaut.
    pub a1_defer_on_a3: bool,
    /// D-058 option A : raffine un `apply` A1 avec le détecteur natif
    /// (Sobel 20, couverture sombre 0,45, cluster ≥ 60 %). Désactivé par
    /// défaut : `cropdetect` reste le seul décideur.
    pub a1_refine_native: bool,
    /// Garde-fou natif sur la bande ambiguë 950–990 px : un `apply` A1 dont la
    /// hauteur active normalisée tombe dans cette bande et dont `barred_frac`
    /// est faible n'est conservé que si `native_letterbox` le confirme.
    /// Désactivé par défaut ; le shadow run a validé 32/32 rejets sur 363 et
    /// 58/58 confirmations sur 361.
    pub a1_native_ambiguous_guard: bool,
    /// Prior d'émission `66 Minutes` : un `apply` A1 sur un projet dont le nom
    /// commence par `66M` repasse en revue (inserts letterboxés récurrents).
    /// Désactivé par défaut.
    pub a1_66m_prior: bool,
    pub a2_margin: f64,
    /// Triage conservateur des revues A2 : `décor bas` hors cible 190–300 %
    /// sans OCR -> noop ; `logo étroit` avec OCR `logo_only` -> noop ;
    /// `bande sombre` confirmée stable -> apply. Désactivé par défaut.
    pub a2_review_triage: bool,
    /// Priors A2 par émission, indexés par nom d'émission du registre
    /// `a2_logo_catalog`. Vide par défaut : aucune émission n'est privilégiée.
    pub a2_emission_priors: BTreeMap<String, A2EmissionPriorConfig>,
    /// Autorise `gap < 0,70` en revue A3 pour une amplitude ≥ 200 px
    /// (R6, validation sur copies). Désactivé par défaut.
    pub a3_relaxed_gap: bool,
    /// Gate OCR du candidat A2 (D-051). Désactivé par défaut : sans flag,
    /// la décision géométrie/luminance reste strictement identique.
    pub a2_ocr: bool,
    /// Modèles PP-OCRv6 det/rec, relatifs à `paths.models` ou absolus.
    pub a2_ocr_det: PathBuf,
    pub a2_ocr_rec: PathBuf,
    /// Bibliothèque ONNX Runtime explicite ; vide = runtime système.
    pub a2_ocr_onnxruntime: Option<PathBuf>,
    /// Threads intra-op ONNX par session det/rec du gate A2. Les deux
    /// sessions sont séquentielles ; cette valeur borne chacune d'elles.
    pub a2_ocr_threads: usize,
    /// Périphérique du gate OCR A2 : `cpu` (défaut) ou `cuda`.
    pub a2_ocr_device: String,
    /// Runtime CPU de repli quand `a2_ocr_device = "cuda"` mais que le runtime
    /// GPU configuré dans `a2_ocr_onnxruntime` est introuvable.
    pub a2_ocr_cpu_onnxruntime: Option<PathBuf>,
    /// Répertoires CUDA/cuDNN supplémentaires pour le runtime OCR A2.
    pub a2_ocr_cuda_lib_dirs: Vec<PathBuf>,
    /// Ajoute automatiquement les répertoires `nvidia/*/lib` voisins de
    /// `a2_ocr_onnxruntime` (site-packages Python) pour le gate OCR CUDA.
    pub a2_ocr_auto_cuda_libs: bool,
    /// Threads du décodeur ffmpeg pour le scan A2 des bandes (0 = défaut
    /// ffmpeg). Un décode H.264 1080p long gagne à dépasser le nombre de
    /// cœurs logiques ; la sortie reste identique.
    pub a2_band_threads: usize,
    /// Registre spatial des logos de programme (D-052). Désactivé par défaut :
    /// la décision A2 reste strictement inchangée. Activé, il annote le logo
    /// et retire son texte du groupe OCR dominant.
    pub a2_logo_prior: bool,
    /// Catalogue TOML, relatif à `paths.models` ou absolu.
    pub a2_logo_catalog: PathBuf,
    /// Détecteur de logos B1/B2 (annotation seule). Désactivé par défaut :
    /// aucune session ONNX n'est ouverte et la décision A2 reste identique.
    pub a2_logo_detector: bool,
    /// Modèle ONNX, relatif à `paths.models` ou absolu.
    pub a2_logo_detector_model: PathBuf,
    /// Bibliothèque ONNX Runtime explicite ; vide = runtime système.
    pub a2_logo_detector_onnxruntime: Option<PathBuf>,
    /// `cuda` (production) ou `cpu` (diagnostic).
    pub a2_logo_detector_device: String,
    /// Taille d'entrée du modèle : 416 (B1) ou 640.
    pub a2_logo_detector_size: u32,
    pub a2_logo_detector_conf: f64,
    pub a2_logo_detector_iou: f64,
    /// Persistance minimale d'un cluster pour `detected` (0,70 en B1).
    pub a2_logo_detector_min_persistence: f64,
    /// `full` (validé B1), `bottom` ou `bottom_left` (essais de résolution).
    pub a2_logo_detector_roi: String,
    /// A7 : associe les logos de la mission email au projet assisté.
    /// Désactivé par défaut, activé après validation sur lots pilotes.
    pub mission_overlay: bool,
    /// A7 : durée maximale d'un `.mov` interprété comme end-card.
    pub mission_end_card_max_s: f64,
    /// A2 : utilise les calques de mission comme masque de logos.
    pub a2_mission_mask: bool,
    /// A7 : fallback global par titre (−30 j / +1 j) ; une mission `no_logo` retrouvée produit un noop, jamais une revue `video_not_in_mission`. Désactivé par défaut.
    pub a7_global_fallback: bool,
    /// Travailleurs médias parallèles du post-traitement (cropdetect A1 et
    /// extraction des frames OCR A2). 1 = séquentiel historique.
    pub workers: usize,
    /// Nombre de projets traités simultanément dans une même exécution post.
    /// 1 = séquentiel historique.
    pub project_concurrency: usize,
    /// Exécute A1 et A2 (bandes + OCR) en parallèle dans un même projet.
    pub overlap_stages: bool,
}

impl Default for PostConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            direct: false,
            suffix: "_assist".into(),
            projects_subfolder: "projets".into(),
            artifacts_subfolder: "post".into(),
            template_prefixes: vec!["M6 - SDM - ".into(), "SDM - ".into()],
            archive_only_prefixes: Vec::new(),
            mission_template: false,
            ffmpeg: PathBuf::from("ffmpeg"),
            ffprobe: PathBuf::from("ffprobe"),
            a1_margin: 1.015,
            a1_defer_on_a3: false,
            a1_refine_native: false,
            a1_native_ambiguous_guard: false,
            a1_66m_prior: false,
            a2_margin: 1.05,
            a2_review_triage: false,
            a2_emission_priors: BTreeMap::new(),
            a3_relaxed_gap: false,
            a2_ocr: false,
            a2_ocr_det: PathBuf::from("qa/PP-OCRv6_det_small.onnx"),
            a2_ocr_rec: PathBuf::from("qa/PP-OCRv6_rec_small.onnx"),
            a2_ocr_onnxruntime: None,
            a2_ocr_threads: 2,
            a2_ocr_device: "cpu".into(),
            a2_ocr_cpu_onnxruntime: None,
            a2_ocr_cuda_lib_dirs: Vec::new(),
            a2_ocr_auto_cuda_libs: true,
            a2_band_threads: 0,
            a2_logo_prior: false,
            a2_logo_catalog: PathBuf::from("qa/source_logos.toml"),
            a2_logo_detector: false,
            a2_logo_detector_model: PathBuf::from("qa/logo_yolox_nano_a2.onnx"),
            a2_logo_detector_onnxruntime: None,
            a2_logo_detector_device: "cuda".into(),
            a2_logo_detector_size: 416,
            a2_logo_detector_conf: 0.30,
            a2_logo_detector_iou: 0.65,
            a2_logo_detector_min_persistence: 0.70,
            a2_logo_detector_roi: "full".into(),
            mission_overlay: false,
            mission_end_card_max_s: 5.0,
            a2_mission_mask: false,
            a7_global_fallback: false,
            workers: 1,
            project_concurrency: 1,
            overlap_stages: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Step8Config {
    pub timeout_s: u64,
    pub cli: PathBuf,
    pub panel_jsx: PathBuf,
    pub panel_config: PathBuf,
    pub docs_subfolder: String,
    pub max_drivers_kept: usize,
    pub post: PostConfig,
}

impl Default for Step8Config {
    fn default() -> Self {
        Self {
            timeout_s: 14_400,
            cli: PathBuf::from("effectcraft-cli"),
            panel_jsx: PathBuf::from("assets/effectcraft/MediaSolution.jsx"),
            panel_config: PathBuf::new(),
            docs_subfolder: "docs".into(),
            max_drivers_kept: 10,
            post: PostConfig::default(),
        }
    }
}

/// Politique de rétention des données de travail. Les sorties finalisées
/// (`paths.finalized`) en sont volontairement exclues : elles ne sont jamais
/// supprimées automatiquement.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RetentionConfig {
    /// Archives d'analyses conservées, en jours. 0 désactive le nettoyage.
    pub archives_days: u64,
    /// Journaux `.log` conservés, en jours. 0 désactive le nettoyage.
    pub logs_days: u64,
    /// Téléchargements conservés, en jours. 0 désactive le nettoyage.
    /// Le nettoyage n'est autorisé que sous `paths.base`.
    pub downloads_days: u64,
    /// Manifestes et rapports JSON conservés, en jours. 0 désactive.
    pub reports_days: u64,
}

impl Default for RetentionConfig {
    fn default() -> Self {
        Self {
            archives_days: 90,
            logs_days: 30,
            downloads_days: 0,
            reports_days: 90,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HardwareConfig {
    pub lock_path: PathBuf,
}

impl Default for HardwareConfig {
    fn default() -> Self {
        Self {
            lock_path: default_hardware_lock_path(),
        }
    }
}

/// Emplacement par défaut du verrou matériel, hors de `/tmp` pour résister
/// aux nettoyages par `systemd-tmpfiles` ou à une suppression manuelle du
/// fichier pendant qu'un processus tient `flock`.
fn default_hardware_lock_path() -> PathBuf {
    if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let runtime_dir = PathBuf::from(runtime_dir);
        if runtime_dir.is_absolute() {
            return runtime_dir.join("workflow-rs-hw.lock");
        }
    }
    #[cfg(unix)]
    {
        // SAFETY: `geteuid` n'a aucune précondition et ne peut pas échouer.
        let uid = unsafe { libc::geteuid() };
        let runtime_dir = PathBuf::from(format!("/run/user/{uid}"));
        if runtime_dir.is_dir() {
            return runtime_dir.join("workflow-rs-hw.lock");
        }
    }
    PathBuf::from("/tmp/workflow-rs-hw.lock")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        let config = Config::default();
        config.validate_common().expect("defaults valides");
    }

    #[test]
    fn mission_overlays_path_is_optional_and_validated() {
        assert_eq!(PathsConfig::default().mission_overlays, None);
        let config =
            Config::from_toml("[paths]\nmission_overlays = \"assets/mission_overlays\"\n").unwrap();
        assert_eq!(
            config.paths.mission_overlays,
            Some(PathBuf::from("assets/mission_overlays"))
        );

        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.paths.mission_overlays = Some(dir.path().join("absent"));
        assert!(config.validate_common().is_err());
        config.paths.mission_overlays = Some(dir.path().to_path_buf());
        assert!(config.validate_common().is_ok());
        assert_eq!(
            config.paths.resolve().mission_overlays,
            Some(dir.path().to_path_buf())
        );
        config.paths.mission_overlays = Some(PathBuf::new());
        assert!(config.validate_common().is_ok());
        assert_eq!(config.paths.resolve().mission_overlays, None);
    }

    #[test]
    fn relative_config_paths_resolve_against_server_workdir() {
        // Given: des chemins relatifs dans un TOML dont server.workdir pointe
        //        vers une racine dédiée, indépendamment du cwd courant.
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("assets/mission_overlays")).unwrap();
        let mut config = Config::default();
        config.server.workdir = dir.path().to_path_buf();
        config.paths.base = PathBuf::from("runtime");
        config.paths.mission_overlays = Some(PathBuf::from("assets/mission_overlays"));
        config.steps.step8.panel_jsx = PathBuf::from("assets/effectcraft/MediaSolution.jsx");

        // Then: la validation et la résolution suivent workdir sans changer
        //       les valeurs brutes du TOML.
        config.validate_common().unwrap();
        let resolved = config.resolved_paths();
        assert_eq!(resolved.base, dir.path().join("runtime"));
        assert_eq!(
            resolved.mission_overlays,
            Some(dir.path().join("assets/mission_overlays"))
        );
        assert_eq!(
            config.resolve_config_path(&config.steps.step8.panel_jsx),
            dir.path().join("assets/effectcraft/MediaSolution.jsx")
        );
        assert_eq!(
            config.paths.mission_overlays,
            Some(PathBuf::from("assets/mission_overlays"))
        );
    }

    #[test]
    fn email_db_relative_path_stays_under_base() {
        let mut config = Config::default();
        config.server.workdir = PathBuf::from("/srv/workflow");
        config.paths.base = PathBuf::from("/srv/workflow/runtime");
        config.email_proxy.db = PathBuf::from("missions.sqlite3");
        assert_eq!(
            config.resolved_paths().email_db,
            PathBuf::from("/srv/workflow/runtime/missions.sqlite3")
        );
        config.email_proxy.db = PathBuf::from("/tmp/ailleurs.sqlite3");
        assert_eq!(
            config.resolved_paths().email_db,
            PathBuf::from("/tmp/ailleurs.sqlite3")
        );
    }

    #[test]
    fn post_defaults_follow_d056() {
        // Given: la configuration par défaut du post-traitement.
        // When:  les valeurs sont lues.
        // Then:  la marge A1 vaut 1,015 et les règles P2 restent opt-in.
        let post = PostConfig::default();
        assert_eq!(post.a1_margin, 1.015);
        assert!(!post.a1_defer_on_a3);
        assert!(!post.a1_refine_native);
        assert!(!post.a1_native_ambiguous_guard);
        assert!(!post.a1_66m_prior);
        assert!(!post.a2_review_triage);
        assert!(post.a2_emission_priors.is_empty());
        assert!(!post.a3_relaxed_gap);
        assert!(!post.a7_global_fallback);
        assert!(!post.a2_logo_detector);
        assert_eq!(post.a2_logo_detector_size, 416);
        assert_eq!(post.a2_logo_detector_conf, 0.30);
        assert_eq!(post.a2_logo_detector_iou, 0.65);
        assert_eq!(post.a2_logo_detector_min_persistence, 0.70);
        assert_eq!(post.a2_logo_detector_roi, "full");
        assert_eq!(post.a2_logo_detector_device, "cuda");
        assert!(!post.mission_template);
    }

    #[test]
    fn post_corpus4_flags_are_typed_and_opt_in() {
        // Given: un TOML explicite avec les correctifs validés par le shadow run.
        // When:  la configuration est chargée.
        // Then:  tous les flags sont typés et le défaut reste désactivé.
        let config = Config::from_toml(
            "[steps.step8.post]\n\
             a1_native_ambiguous_guard = true\n\
             a1_66m_prior = true\n\
             a2_review_triage = true\n\
             a7_global_fallback = true\n\
             [steps.step8.post.a2_emission_priors.\"Les Marseillais\"]\n\
             review_only = true\n\
             [steps.step8.post.a2_emission_priors.\"Un Jour Un Doc\"]\n\
             review_banner_apply = true\n",
        )
        .unwrap();
        let post = &config.steps.step8.post;
        assert!(post.a1_native_ambiguous_guard);
        assert!(post.a1_66m_prior);
        assert!(post.a2_review_triage);
        assert!(post.a7_global_fallback);
        assert!(post.a2_emission_priors["Les Marseillais"].review_only);
        assert!(post.a2_emission_priors["Un Jour Un Doc"].review_banner_apply);
        let defaults = PostConfig::default();
        assert!(!defaults.a1_native_ambiguous_guard);
        assert!(!defaults.a1_66m_prior);
        assert!(!defaults.a2_review_triage);
        assert!(!defaults.a7_global_fallback);
        assert!(defaults.a2_emission_priors.is_empty());
    }

    #[test]
    fn a2_emission_prior_rejects_unknown_fields() {
        // Given: un prior avec une clé inconnue.
        // When:  la configuration est chargée.
        // Then:  `deny_unknown_fields` rejette la faute explicitement.
        let error = Config::from_toml(
            "[steps.step8.post.a2_emission_priors.\"Les Marseillais\"]\n\
             review_ony = true\n",
        )
        .unwrap_err();
        let message = format!("{error}");
        assert!(message.contains("unknown"), "{message}");
    }

    #[test]
    fn mission_template_flag_is_typed_and_opt_in() {
        // Given: un TOML explicite avec le déclenchement mission.
        // When:  la configuration est chargée.
        // Then:  le champ est typé et reste désactivé par défaut.
        let config = Config::from_toml("[steps.step8.post]\nmission_template = true\n").unwrap();
        assert!(config.steps.step8.post.mission_template);
        assert!(!PostConfig::default().mission_template);
    }

    #[test]
    fn post_logo_detector_flags_are_typed() {
        // Given: un TOML explicite avec le détecteur B1/B2.
        // When:  la configuration est chargée.
        // Then:  les champs sont typés et le défaut reste désactivé.
        let config = Config::from_toml(
            "[steps.step8.post]\n\
             a2_logo_detector = true\n\
             a2_logo_detector_model = \"qa/logo.onnx\"\n\
             a2_logo_detector_device = \"cpu\"\n\
             a2_logo_detector_size = 640\n\
             a2_logo_detector_conf = 0.25\n\
             a2_logo_detector_iou = 0.45\n\
             a2_logo_detector_min_persistence = 0.75\n\
             a2_logo_detector_roi = \"bottom_left\"\n",
        )
        .unwrap();
        let post = &config.steps.step8.post;
        assert!(post.a2_logo_detector);
        assert_eq!(post.a2_logo_detector_model, PathBuf::from("qa/logo.onnx"));
        assert_eq!(post.a2_logo_detector_device, "cpu");
        assert_eq!(post.a2_logo_detector_size, 640);
        assert_eq!(post.a2_logo_detector_conf, 0.25);
        assert_eq!(post.a2_logo_detector_iou, 0.45);
        assert_eq!(post.a2_logo_detector_min_persistence, 0.75);
        assert_eq!(post.a2_logo_detector_roi, "bottom_left");
        assert!(!PostConfig::default().a2_logo_detector);
    }

    #[test]
    fn post_logo_detector_values_are_validated() {
        // Given: des valeurs hors bornes pour le détecteur.
        // When:  la configuration commune est validée.
        // Then:  device, taille, seuils et ROI sont refusés.
        let mut config = Config::default();
        config.steps.step8.post.a2_logo_detector_device = "metal".into();
        assert!(config.validate_common().is_err());
        config.steps.step8.post.a2_logo_detector_device = "cuda".into();
        config.steps.step8.post.a2_logo_detector_size = 300;
        assert!(config.validate_common().is_err());
        config.steps.step8.post.a2_logo_detector_size = 416;
        config.steps.step8.post.a2_logo_detector_conf = 1.5;
        assert!(config.validate_common().is_err());
        config.steps.step8.post.a2_logo_detector_conf = 0.30;
        config.steps.step8.post.a2_logo_detector_min_persistence = -0.1;
        assert!(config.validate_common().is_err());
        config.steps.step8.post.a2_logo_detector_min_persistence = 0.70;
        config.steps.step8.post.a2_logo_detector_roi = "top_right".into();
        assert!(config.validate_common().is_err());
    }

    #[test]
    fn post_native_refine_flag_is_typed() {
        // Given: un TOML explicite avec le flag D-058.
        // When:  la configuration est chargée.
        // Then:  le booléen est accepté par deny_unknown_fields et le défaut
        //        reste false.
        let config = Config::from_toml("[steps.step8.post]\na1_refine_native = true\n").unwrap();
        assert!(config.steps.step8.post.a1_refine_native);
        assert!(!PostConfig::default().a1_refine_native);
    }

    #[test]
    fn post_p2_flags_are_typed() {
        // Given: un TOML explicite avec les deux flags P2.
        // When:  la configuration est chargée.
        // Then:  les booléens sont acceptés par deny_unknown_fields.
        let config =
            Config::from_toml("[steps.step8.post]\na1_defer_on_a3 = true\na3_relaxed_gap = true\n")
                .unwrap();
        assert!(config.steps.step8.post.a1_defer_on_a3);
        assert!(config.steps.step8.post.a3_relaxed_gap);
        assert_eq!(config.steps.step8.post.a1_margin, 1.015);
    }

    #[test]
    fn template_prefixes_default_and_legacy_scalar() {
        // Given: la configuration par défaut et deux TOML, scalaire historique
        //        puis liste.
        // When:  les champs sont lus.
        // Then:  les deux nommages SDM sont actifs et l'alias scalaire reste
        //        accepté.
        assert_eq!(
            PostConfig::default().template_prefixes,
            vec!["M6 - SDM - ".to_string(), "SDM - ".to_string()]
        );
        let legacy =
            Config::from_toml("[steps.step8.post]\ntemplate_prefix = \"SDM - \"\n").unwrap();
        assert_eq!(
            legacy.steps.step8.post.template_prefixes,
            vec!["SDM - ".to_string()]
        );
        let list = Config::from_toml(
            "[steps.step8.post]\ntemplate_prefixes = [\"M6 - SDM - \", \"SDM - \"]\n",
        )
        .unwrap();
        assert_eq!(
            list.steps.step8.post.template_prefixes,
            vec!["M6 - SDM - ".to_string(), "SDM - ".to_string()]
        );
    }

    #[test]
    fn template_prefixes_must_not_overlap() {
        let mut config = Config::default();
        config.steps.step8.post.template_prefixes = vec!["SDM".into(), "SDM - ".into()];
        assert!(config.validate_common().is_err());
        config.steps.step8.post.template_prefixes = vec!["".into()];
        assert!(config.validate_common().is_err());
        config.steps.step8.post.template_prefixes = Vec::new();
        assert!(config.validate_common().is_ok());
    }

    #[test]
    fn archive_only_prefixes_must_not_overlap() {
        let mut config = Config::default();
        config.steps.step8.post.archive_only_prefixes = vec!["M6 - SDM".into()];
        assert!(config.validate_common().is_err());
        config.steps.step8.post.archive_only_prefixes = vec!["SDM - ".into()];
        assert!(config.validate_common().is_err());
        config.steps.step8.post.archive_only_prefixes = vec!["W9 - LPHDF".into()];
        assert!(config.validate_common().is_ok());
        config.steps.step8.post.archive_only_prefixes = vec!["".into()];
        assert!(config.validate_common().is_err());
    }

    #[test]
    fn unknown_key_is_rejected() {
        let error = Config::from_toml("[server]\ninconnu = 1\n").unwrap_err();
        assert!(error.to_string().contains("inconnu"));
    }

    #[test]
    fn retention_section_is_typed() {
        let config = Config::from_toml("[retention]\narchives_days = 12\nlogs_days = 7\n").unwrap();
        assert_eq!(config.retention.archives_days, 12);
        assert_eq!(config.retention.logs_days, 7);
        assert_eq!(config.retention.downloads_days, 0);
        assert_eq!(config.retention.reports_days, 90);
    }

    #[test]
    fn worker_token_default_is_rejected_for_server() {
        let config = Config::default();
        assert!(config.validate_server().is_err());
    }

    #[test]
    fn step3_thresholds_are_validated() {
        let mut config = Config::default();
        config.steps.step3.vad_threshold = 1.5;
        assert!(config.validate_common().is_err());
        let mut config = Config::default();
        config.steps.step3.adaptive_threshold = 0;
        assert!(config.validate_common().is_err());
    }

    #[test]
    fn numeric_post_and_step_limits_are_validated() {
        fn assert_invalid(mutate: impl Fn(&mut Config)) {
            let mut config = Config::default();
            mutate(&mut config);
            assert!(config.validate_common().is_err());
        }
        for margin in [f64::NAN, f64::INFINITY, 0.0, -1.0, 0.9] {
            assert_invalid(|config| config.steps.step8.post.a1_margin = margin);
            assert_invalid(|config| config.steps.step8.post.a2_margin = margin);
        }
        assert_invalid(|config| config.steps.default_timeout_s = 0);
        assert_invalid(|config| config.steps.step8.post.a2_ocr_threads = 0);
        for weight in [f64::NAN, f64::INFINITY, -0.1, 1.1] {
            assert_invalid(|config| config.steps.step6.confidence_weight = weight);
        }
        let mut config = Config::default();
        config.steps.default_timeout_s = 1;
        config.steps.step8.post.a2_ocr_threads = 1;
        config.steps.step6.confidence_weight = 1.0;
        assert!(config.validate_common().is_ok());
    }

    #[test]
    fn download_max_bytes_is_validated_and_overridable() {
        let mut config = Config::default();
        config.download.max_download_bytes = 0;
        assert!(config.validate_common().is_err());
        let mut config =
            Config::from_toml("[download]\nmax_download_bytes = 34359738368\n").unwrap();
        assert_eq!(config.download.max_download_bytes, 34_359_738_368);
        config
            .apply_env_lookup(|name| (name == "DOWNLOAD_MAX_DOWNLOAD_BYTES").then(|| "1024".into()))
            .unwrap();
        assert_eq!(config.download.max_download_bytes, 1024);
    }

    #[test]
    fn env_override_applies_secret() {
        let mut config = Config::default();
        config
            .apply_env_lookup(|name| match name {
                "WORKFLOW_SERVER_SECRET_KEY" => Some("secret".into()),
                "WORKFLOW_SERVER_WORKER_TOKEN" => Some("token".into()),
                _ => None,
            })
            .unwrap();
        assert_eq!(config.server.secret_key, "secret");
        assert_eq!(config.server.worker_token, "token");
    }

    #[test]
    fn invalid_env_override_is_rejected() {
        let mut config = Config::default();
        let error = config
            .apply_env_lookup(|name| (name == "WORKFLOW_SERVER_PORT").then(|| "abc".into()))
            .unwrap_err();
        assert!(error.to_string().contains("WORKFLOW_SERVER_PORT"));
    }

    #[test]
    fn invalid_bool_env_override_is_rejected() {
        let mut config = Config::default();
        let error = config
            .apply_env_lookup(|name| (name == "WORKFLOW_WEBHOOK_ENABLED").then(|| "oui".into()))
            .unwrap_err();
        assert!(error.to_string().contains("WORKFLOW_WEBHOOK_ENABLED"));
    }

    #[test]
    fn default_hardware_lock_is_user_scoped_or_explicitly_configured() {
        let config = Config::from_toml("").unwrap();
        assert!(config
            .hardware
            .lock_path
            .file_name()
            .is_some_and(|name| name == "workflow-rs-hw.lock"));
        let configured =
            Config::from_toml("[hardware]\nlock_path = \"/tmp/custom.lock\"\n").unwrap();
        assert_eq!(
            configured.hardware.lock_path,
            PathBuf::from("/tmp/custom.lock")
        );
    }

    #[test]
    fn non_loopback_host_requires_allow_remote_and_reverse_proxy_auth() {
        let mut config = Config::default();
        config.server.worker_token = "token".into();
        config.server.host = "0.0.0.0".into();
        assert!(config.validate_server().is_err());
        config.server.allow_remote = true;
        let error = config.validate_server().unwrap_err().to_string();
        assert!(error.contains("reverse_proxy_auth"));
        assert!(error.contains("reverse proxy authentifiant"));
        config.server.reverse_proxy_auth = true;
        assert!(config.validate_server().is_ok());
    }

    #[test]
    fn secret_key_does_not_gate_remote_access() {
        // Given: un serveur distant déclaré derrière un reverse proxy
        // authentifiant, avec une secret_key vide ou préfixée dev-.
        // Then:  la validation l'accepte : secret_key est ignorée.
        let mut config = Config::default();
        config.server.worker_token = "runtime-token".into();
        config.server.host = "0.0.0.0".into();
        config.server.allow_remote = true;
        config.server.reverse_proxy_auth = true;
        config.server.secret_key = String::new();
        assert!(config.validate_server().is_ok());
        config.server.secret_key = "dev-secret-key".into();
        assert!(config.validate_server().is_ok());
    }

    #[test]
    fn reverse_proxy_auth_has_an_env_override() {
        let mut config = Config::default();
        config
            .apply_env_lookup(|name| {
                (name == "WORKFLOW_SERVER_REVERSE_PROXY_AUTH").then(|| "true".into())
            })
            .unwrap();
        assert!(config.server.reverse_proxy_auth);
        let error = config
            .apply_env_lookup(|name| {
                (name == "WORKFLOW_SERVER_REVERSE_PROXY_AUTH").then(|| "peut-etre".into())
            })
            .unwrap_err();
        assert!(error
            .to_string()
            .contains("WORKFLOW_SERVER_REVERSE_PROXY_AUTH"));
    }

    #[test]
    fn empty_secret_key_is_accepted() {
        let mut config = Config::default();
        config.server.worker_token = "token".into();
        assert!(config.validate_server().is_ok());
    }

    #[test]
    fn step1_source_dir_defaults_to_the_resolved_downloads() {
        // Given: une configuration sans steps.step1.source_dir explicite.
        // When:  le répertoire est demandé.
        // Then:  il suit paths.base, donc WORKFLOW_PATHS_BASE isole STEP1.
        let mut config = Config::default();
        config.paths.base = PathBuf::from("/srv/workflow/runtime");
        assert_eq!(
            config.step1_source_dir(),
            PathBuf::from("/srv/workflow/runtime/downloads")
        );
        config
            .apply_env_lookup(|name| {
                (name == "WORKFLOW_PATHS_BASE").then(|| "/tmp/workflow-isole".into())
            })
            .unwrap();
        assert_eq!(
            config.step1_source_dir(),
            PathBuf::from("/tmp/workflow-isole/downloads")
        );
        config
            .apply_env_lookup(|name| {
                (name == "WORKFLOW_PATHS_DOWNLOADS").then(|| "/tmp/inbox".into())
            })
            .unwrap();
        assert_eq!(config.step1_source_dir(), PathBuf::from("/tmp/inbox"));
    }

    #[test]
    fn explicit_step1_source_dir_wins_over_the_derived_default() {
        let mut config = Config::default();
        config.paths.base = PathBuf::from("/srv/runtime");
        config.steps.step1.source_dir = PathBuf::from("/srv/archives");
        assert_eq!(config.step1_source_dir(), PathBuf::from("/srv/archives"));
    }

    #[test]
    fn workflow_paths_base_isolates_all_derived_paths() {
        // Given: une configuration dont seuls base et les chemins non
        //        dérivables restent explicites.
        // When:  WORKFLOW_PATHS_BASE est injecté.
        // Then:  projets, archives, logs, téléchargements et base d'historique
        //        suivent la nouvelle racine sans édition du TOML.
        let mut config = Config::default();
        config.paths.base = PathBuf::from("/srv/runtime");
        config
            .apply_env_lookup(|name| {
                (name == "WORKFLOW_PATHS_BASE").then(|| "/tmp/isolated".into())
            })
            .unwrap();
        let resolved = config.paths.resolve();
        assert_eq!(
            resolved.projects,
            PathBuf::from("/tmp/isolated/projets_extraits")
        );
        assert_eq!(resolved.archives, PathBuf::from("/tmp/isolated/archives"));
        assert_eq!(resolved.logs, PathBuf::from("/tmp/isolated/logs"));
        assert_eq!(resolved.downloads, PathBuf::from("/tmp/isolated/downloads"));
        assert_eq!(
            resolved.history_db,
            PathBuf::from("/tmp/isolated/download_history.sqlite3")
        );
        assert_eq!(
            config.step1_source_dir(),
            PathBuf::from("/tmp/isolated/downloads")
        );
    }
}
