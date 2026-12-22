//! Schémas JSON, constantes et arrondis décimaux compatibles Python (`round2`,
//! `round4`, `round_to`). L'ordre des clés est préservé via `preserve_order`.
//!
//! Voir aussi `docs/crates/workflow-core-schema.md`.

pub mod ae;
pub mod audio;
pub mod round;
pub mod tracking;

pub const AUDIO_SUFFIX: &str = "_audio.json";
pub const TRACKING_SUFFIX: &str = "_tracking.json";
pub const AE_SUFFIX: &str = "_ae.json";

pub const VIDEO_EXTENSIONS: &[&str] = &[".mp4", ".mov", ".avi", ".mkv", ".webm"];
