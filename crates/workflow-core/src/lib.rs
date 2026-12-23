//! Socle partagé de `workflow-rs` : configuration TOML typée, chemins résolus,
//! isolation `paths.base`, écritures atomiques, verrou matériel et missions A7.
//!
//! Voir aussi `docs/crates/workflow-core-schema.md`.

pub mod config;
pub mod csv;
pub mod error;
pub mod fsutil;
pub mod isolation;
pub mod lock;
pub mod mission;
pub mod paths;

pub use config::{Config, DownloadConfig, EmailProxyConfig, WebhookConfig};
pub use csv::split_csv_line;
pub use error::ConfigError;
pub use isolation::validate_isolation;
pub use lock::HardwareLock;
pub use mission::{
    ClientMission, MissionIndexEntry, MissionLink, MissionWarning, SdmTemplateIndex,
    SdmTemplateMatch, VideoInstruction, VideoMatch, VIDEO_EXTENSIONS,
};
pub use paths::ResolvedPaths;
