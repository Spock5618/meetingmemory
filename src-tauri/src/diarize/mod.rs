mod cluster;
mod config;
mod embed;
mod error;
mod fbank;
mod onnx;
mod segment;
mod wav;

#[cfg(test)]
mod tests;

use std::fmt;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

use crate::db::models::TimeRange;

pub use config::{
    DiarizeConfig, EMBEDDING_MODEL_ID, ENV_EMBEDDING_MODEL, ENV_SEGMENTATION_MODEL, ENV_THREADS,
    MODEL_VERSION, SAMPLE_RATE, SEGMENTATION_MODEL_ID,
};
pub use error::{DiarizeError, DiarizeResult};

pub use self::cluster::UNKNOWN_LABEL;
use self::cluster::cluster_spans;
use self::embed::{Embedder, OnnxEmbedder};
use self::segment::{OnnxSegmenter, collect_activity, extract_segments};
use self::wav::ms_to_samples;

/// One diarization turn. `local_label` is canonical (`SPK_00`, `SPK_UNKNOWN`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub start_ms: i64,
    pub end_ms: i64,
    pub local_label: String,
}

/// A meeting-local speaker cluster with its centroid and quality.
#[derive(Clone, PartialEq)]
pub struct Cluster {
    pub local_label: String,
    pub turns: Vec<TimeRange>,
    pub speech_ms: i64,
    /// L2-normalized centroid of exclusive segment embeddings.
    pub embedding: Vec<f32>,
    pub dim: usize,
    /// Mean cosine between exclusive segment embeddings and the centroid.
    pub quality: f64,
    /// Number of exclusive segments that entered the centroid. For
    /// `SPK_UNKNOWN` this is the number of fallback segments, which is not the
    /// same as the number of turns.
    pub samples: i64,
}

impl fmt::Debug for Cluster {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cluster")
            .field("local_label", &self.local_label)
            .field("turns", &self.turns)
            .field("speech_ms", &self.speech_ms)
            .field("embedding", &format_args!("[redacted; dim={}]", self.dim))
            .field("dim", &self.dim)
            .field("quality", &self.quality)
            .field("samples", &self.samples)
            .finish()
    }
}

/// Which models produced this diarization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiarizationModel {
    pub segmentation_model: String,
    pub embedding_model: String,
    pub model_version: String,
    pub dim: usize,
}

/// Diagnostics returned to the caller. Timings are not persisted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiarizationStats {
    pub duration_ms: i64,
    pub segments: usize,
    pub clusters: usize,
    pub segmentation_ms: u64,
    pub clustering_ms: u64,
    pub total_ms: u64,
}

/// Result of one local diarization run.
#[derive(Debug, Clone, PartialEq)]
pub struct Diarization {
    pub duration_ms: i64,
    pub turns: Vec<Turn>,
    pub clusters: Vec<Cluster>,
    pub model: DiarizationModel,
    pub stats: DiarizationStats,
}

struct Sessions {
    segmenter: OnnxSegmenter,
    embedder: OnnxEmbedder,
}

/// Local diarizer backed by ONNX Runtime.
///
/// Models are loaded once; inference is serialized behind a mutex because
/// `ort::Session::run` needs exclusive access.
pub struct Diarizer {
    config: DiarizeConfig,
    _environment: ort::environment::Environment,
    sessions: Mutex<Sessions>,
}

impl Diarizer {
    pub fn new(config: DiarizeConfig) -> DiarizeResult<Self> {
        config.validate()?;
        validate_model(&config.segmentation_model, "segmentation")?;
        validate_model(&config.embedding_model, "embedding")?;

        let environment = onnx::environment()?;
        let window_samples = ms_to_samples(config.window_ms).max(1);
        let segmenter = OnnxSegmenter::new(
            &environment,
            &config.segmentation_model,
            config.threads,
            window_samples,
        )?;
        let embedder = OnnxEmbedder::new(&environment, &config.embedding_model, config.threads)?;

        Ok(Self {
            config,
            _environment: environment,
            sessions: Mutex::new(Sessions {
                segmenter,
                embedder,
            }),
        })
    }

    pub fn config(&self) -> &DiarizeConfig {
        &self.config
    }

    pub fn diarize(&self, wav_path: &Path) -> DiarizeResult<Diarization> {
        let started = Instant::now();
        let audio = wav::read_wav(wav_path)?;
        let duration_ms = audio.duration_ms();

        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| DiarizeError::LockPoisoned)?;

        let segmentation_started = Instant::now();
        let activity = collect_activity(
            &mut sessions.segmenter,
            &audio,
            self.config.window_ms,
            self.config.shift_ms,
            self.config.frame_step_ms,
        )?;
        let segmentation_ms = segmentation_started.elapsed().as_millis() as u64;

        let spans = extract_segments(
            &activity,
            self.config.frame_step_ms,
            self.config.activity_threshold,
            self.config.max_gap_ms,
            self.config.min_turn_ms,
            self.config.max_overlap_ratio,
        );
        drop(activity);

        let clustering_started = Instant::now();
        let (turns, clusters) =
            cluster_spans(&spans, &audio, &mut sessions.embedder, &self.config)?;
        let clustering_ms = clustering_started.elapsed().as_millis() as u64;

        let model = DiarizationModel {
            segmentation_model: self.config.segmentation_model_id.clone(),
            embedding_model: self.config.embedding_model_id.clone(),
            model_version: self.config.model_version.clone(),
            dim: sessions.embedder.dim(),
        };

        Ok(Diarization {
            duration_ms,
            stats: DiarizationStats {
                duration_ms,
                segments: spans.len(),
                clusters: clusters.len(),
                segmentation_ms,
                clustering_ms,
                total_ms: started.elapsed().as_millis() as u64,
            },
            turns,
            clusters,
            model,
        })
    }
}

impl fmt::Debug for Diarizer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Diarizer")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

fn validate_model(path: &Path, kind: &'static str) -> DiarizeResult<()> {
    let metadata = std::fs::metadata(path).map_err(|error| {
        let message = if error.kind() == std::io::ErrorKind::NotFound {
            format!("the {kind} model was not found")
        } else {
            format!("the {kind} model could not be read")
        };
        DiarizeError::ModelLoad(message)
    })?;
    if !metadata.is_file() {
        return Err(DiarizeError::ModelLoad(format!(
            "the {kind} model path is not a file"
        )));
    }
    if metadata.len() == 0 {
        return Err(DiarizeError::ModelLoad(format!(
            "the {kind} model file is empty"
        )));
    }
    Ok(())
}
