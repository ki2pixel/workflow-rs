//! Implémentations des étapes STEP1 à STEP8 (`step1` … `step8`), du bypass
//! direct SDM/LPHDF (`template`), du post-traitement A5/A6/A7 (`post`), du
//! contrôle qualité read-only (`qa`), des helpers partagés (`vision`) et de la
//! rétention (`retention`).
//!
//! Voir aussi `docs/pipeline/00-vue-ensemble.md`.

pub mod error;
pub mod media;
pub mod post;
pub mod process;
pub mod qa;
pub mod retention;
pub mod step1;
pub mod step2;
#[cfg(unix)]
pub mod step3;
#[cfg(unix)]
pub mod step4;
pub mod step5;
pub mod step6;
pub mod step7;
pub mod step8;
pub mod template;
#[cfg(all(test, unix))]
mod test_support;
mod value;
pub mod vision;

pub use error::StepError;
