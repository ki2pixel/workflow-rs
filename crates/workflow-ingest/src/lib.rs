//! Ingestion des liens Dropbox / R2 et cache des missions `email_proxy.php`.
//!
//! Ce crate est l'unique implémentation du moniteur webhook, de l'historique
//! SQLite (`download_history.sqlite3`), du téléchargement reprenable
//! anti-SSRF, du suivi des téléchargements pour l'interface et du cache séparé
//! `email_missions.sqlite3`. Le serveur ne fait que l'exposer.
//!
//! Voir aussi `docs/crates/workflow-ingest.md`.

pub mod download;
pub mod email;
pub mod error;
pub mod history;
mod http_safety;
pub mod monitor;
pub mod service;
pub mod tracker;
pub mod url;
pub mod webhook;

pub use download::{DownloadResult, Downloader, ErrorKind};
pub use email::{
    import_eml, mission_for_video, parse_eml, parse_index_text, EmailMissionStore,
    EmailProxyClient, EmailSyncReport, EmlImportReport, MissionLookup, MissionResolution,
};
pub use error::{IngestError, IngestResult};
pub use history::{cooldown_remaining_s, FailureRecord, HistoryRepository, ImportReport};
pub use monitor::{plan_downloads, DownloadPlan, PlanContext};
pub use service::{validate_monitor_startup, IngestionService, MonitorHandle, MonitorStatus};
pub use tracker::{DownloadRecord, DownloadTracker};
pub use url::{classify_url_type, normalize_url};
pub use webhook::{parse_records, WebhookClient, WebhookRecord, WebhookStatus};
