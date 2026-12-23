use anyhow::{Context, Result};
use serde::Serialize;
use std::fs::{self, File};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const TOTAL_FRAMES_WIDTH: usize = 20;

use super::tracking::OutputObject;

#[derive(Debug, Clone, Serialize)]
pub struct Resolution {
    pub width: usize,
    pub height: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Metadata {
    pub video_path: String,
    pub original_fps: f64,
    pub resolution: Resolution,
    pub total_frames_processed: Option<u64>,
    pub engine: String,
    pub tracking_method: String,
}

#[derive(Serialize)]
struct FrameRef<'a> {
    frame: u64,
    tracked_objects: &'a [OutputObject],
}

/// Écrit le JSON STEP4 au fil de l'eau, sans matérialiser les frames.
pub struct StreamingJson {
    writer: BufWriter<File>,
    temp: TempPath,
    first: bool,
    total_frames_offset: u64,
}

struct TempPath {
    path: PathBuf,
    published: bool,
}

impl Drop for TempPath {
    fn drop(&mut self) {
        if !self.published {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl StreamingJson {
    pub fn create(path: &Path, metadata: &Metadata) -> Result<Self> {
        let (temp_path, file) = workflow_core::fsutil::create_hidden_temp(path)
            .with_context(|| format!("création du JSON STEP4 près de {}", path.display()))?;
        let temp = TempPath {
            path: temp_path,
            published: false,
        };
        let mut writer = BufWriter::with_capacity(256 * 1024, file);
        let mut header_metadata = metadata.clone();
        // Le nombre réel de frames n'est connu qu'en fin de décodage : on
        // réserve un champ de largeur fixe dans le JSON streaming puis on le
        // complète avant publication.
        header_metadata.total_frames_processed = Some(0);
        let mut serialized = Vec::new();
        serde_json::to_writer_pretty(&mut serialized, &header_metadata)
            .context("sérialisation metadata")?;
        let marker = b"\"total_frames_processed\": 0";
        let marker_start = serialized
            .windows(marker.len())
            .position(|window| window == marker)
            .context("champ total_frames_processed absent de la metadata STEP4")?;
        let value_offset = marker_start + marker.len() - 1;
        let placeholder = format!("{:>width$}", 0, width = TOTAL_FRAMES_WIDTH);
        let mut adjusted =
            Vec::with_capacity(serialized.len() + placeholder.len().saturating_sub(1));
        adjusted.extend_from_slice(&serialized[..value_offset]);
        adjusted.extend_from_slice(placeholder.as_bytes());
        adjusted.extend_from_slice(&serialized[value_offset + 1..]);
        let prefix = b"{\n  \"metadata\": ";
        writer.write_all(prefix)?;
        let total_frames_offset = (prefix.len() + value_offset) as u64;
        writer.write_all(&adjusted)?;
        writer.write_all(b",\n  \"frames\": [\n")?;
        Ok(Self {
            writer,
            temp,
            first: true,
            total_frames_offset,
        })
    }

    pub fn push(&mut self, frame: u64, objects: &[OutputObject]) -> Result<()> {
        if !self.first {
            self.writer.write_all(b",\n")?;
        }
        self.first = false;
        self.writer.write_all(b"    ")?;
        serde_json::to_writer(
            &mut self.writer,
            &FrameRef {
                frame,
                tracked_objects: objects,
            },
        )
        .context("sérialisation frame STEP4")?;
        Ok(())
    }

    pub fn finish(mut self, destination: &Path, total_frames_processed: u64) -> Result<()> {
        self.writer.write_all(b"\n  ]\n}\n")?;
        self.writer.flush()?;
        let mut file = self
            .writer
            .into_inner()
            .map_err(|error| error.into_error())
            .context("fermeture du JSON STEP4")?;
        let value = format!(
            "{:>width$}",
            total_frames_processed,
            width = TOTAL_FRAMES_WIDTH
        );
        if value.len() != TOTAL_FRAMES_WIDTH {
            anyhow::bail!("total_frames_processed dépasse {TOTAL_FRAMES_WIDTH} chiffres");
        }
        file.seek(SeekFrom::Start(self.total_frames_offset))
            .context("positionnement du champ total_frames_processed")?;
        file.write_all(value.as_bytes())?;
        file.seek(SeekFrom::End(0))?;
        file.sync_all().context("synchronisation du JSON STEP4")?;
        drop(file);
        workflow_core::fsutil::publish(&self.temp.path, destination)
            .with_context(|| format!("publication de {}", destination.display()))?;
        self.temp.published = true;
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.temp.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_valid_streaming_json() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("tracking.json");
        let metadata = Metadata {
            video_path: "video.mp4".into(),
            original_fps: 25.0,
            resolution: Resolution {
                width: 1280,
                height: 720,
            },
            total_frames_processed: Some(0),
            engine: "blazeface_tpu".into(),
            tracking_method: "kdtree_tpu".into(),
        };
        let writer = StreamingJson::create(&path, &metadata).unwrap();
        writer.finish(&path, 0).unwrap();
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["metadata"]["engine"], "blazeface_tpu");
        assert!(value["frames"].as_array().unwrap().is_empty());
    }

    #[test]
    fn finish_patches_total_frames_processed_after_decoding() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("tracking.json");
        let metadata = Metadata {
            video_path: "video.mp4".into(),
            original_fps: 25.0,
            resolution: Resolution {
                width: 1280,
                height: 720,
            },
            total_frames_processed: Some(999),
            engine: "blazeface_tpu".into(),
            tracking_method: "kdtree_tpu".into(),
        };
        let mut writer = StreamingJson::create(&path, &metadata).unwrap();
        writer.push(1, &[]).unwrap();
        writer.finish(&path, 1).unwrap();
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["metadata"]["total_frames_processed"], 1);
        assert_eq!(value["frames"].as_array().unwrap().len(), 1);
        let leftovers = fs::read_dir(directory.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp."))
            .count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn dropping_unfinished_writer_removes_temp_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("tracking.json");
        let metadata = Metadata {
            video_path: "video.mp4".into(),
            original_fps: 25.0,
            resolution: Resolution {
                width: 1280,
                height: 720,
            },
            total_frames_processed: Some(0),
            engine: "blazeface_tpu".into(),
            tracking_method: "kdtree_tpu".into(),
        };
        let writer = StreamingJson::create(&path, &metadata).unwrap();
        let temp = writer.path().to_path_buf();
        assert!(temp.is_file());
        drop(writer);
        assert!(!temp.exists());
        assert!(!path.exists());
    }
}
