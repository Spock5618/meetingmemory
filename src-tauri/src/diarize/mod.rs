mod cluster;
mod config;
mod embed;
mod error;
mod fbank;
mod gate;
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
pub use gate::apply_speech_gate;

pub use self::cluster::UNKNOWN_LABEL;
use self::cluster::{cluster_spans, cosine as range_cosine, weighted_mean as range_centroid};
use self::embed::{Embedder, OnnxEmbedder};
use self::segment::{OnnxSegmenter, collect_activity, extract_segments};
use self::wav::{WavAudio, ms_to_samples};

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
    /// Short-window ranges owned by this cluster alone (UX-003).
    pub exclusive_turns: Vec<TimeRange>,
    /// Short-window ranges where this cluster is active, including overlap.
    pub active_turns: Vec<TimeRange>,
    pub speech_ms: i64,
    /// L2-normalized centroid of exclusive segment embeddings.
    pub embedding: Vec<f32>,
    pub dim: usize,
    /// Mean cosine between exclusive segment embeddings and the centroid.
    pub quality: f64,
    /// Number of exclusive segments that entered the centroid. After UX-010
    /// this is the sum over clusters merged into or attached to this one, while
    /// the centroid itself is not recomputed from those extra segments. For
    /// `SPK_UNKNOWN` this is the number of fallback segments, which is not the
    /// same as the number of turns.
    pub samples: i64,
}

impl fmt::Debug for Cluster {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cluster")
            .field("local_label", &self.local_label)
            .field("turns", &self.turns)
            .field("exclusive_turns", &self.exclusive_turns)
            .field("active_turns", &self.active_turns)
            .field("speech_ms", &self.speech_ms)
            .field("embedding", &format_args!("[redacted; dim={}]", self.dim))
            .field("dim", &self.dim)
            .field("quality", &self.quality)
            .field("samples", &self.samples)
            .finish()
    }
}

/// Embedding of an arbitrary audio range, recomputed from the WAV.
///
/// `Debug` redacts the vector: it is biometric data and must not leak into logs.
#[derive(Clone, PartialEq)]
pub struct RangeEmbedding {
    /// L2-normalized centroid of the range windows.
    pub embedding: Vec<f32>,
    pub dim: usize,
    /// Mean cosine of the windows to the centroid.
    pub quality: f64,
    /// Number of windows that entered the centroid.
    pub samples: i64,
}

impl fmt::Debug for RangeEmbedding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RangeEmbedding")
            .field("embedding", &format_args!("[redacted; dim={}]", self.dim))
            .field("dim", &self.dim)
            .field("quality", &self.quality)
            .field("samples", &self.samples)
            .finish()
    }
}

/// One existing cluster whose short windows must be recomputed.
#[derive(Clone, PartialEq)]
pub struct AttributionTarget {
    pub local_label: String,
    pub turns: Vec<TimeRange>,
    pub embedding: Vec<f32>,
    pub dim: usize,
}

impl fmt::Debug for AttributionTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AttributionTarget")
            .field("local_label", &self.local_label)
            .field("turns", &self.turns)
            .field("embedding", &format_args!("[redacted; dim={}]", self.dim))
            .finish()
    }
}

/// Short-window ranges recomputed for one existing cluster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributionRanges {
    pub local_label: String,
    pub exclusive_turns: Vec<TimeRange>,
    pub active_turns: Vec<TimeRange>,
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

    /// Embedding dimension reported by the loaded model. The settings layer
    /// compares it with the catalog before activating a model.
    pub fn embedding_dim(&self) -> DiarizeResult<usize> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| DiarizeError::LockPoisoned)?;
        Ok(sessions.embedder.dim())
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

    /// Recompute one centroid per audio range from the normalized WAV.
    ///
    /// Each range is a list of disjoint turns. Long turns are split into
    /// windows of at most `embed_window_ms`; the centroid is weighted by window
    /// duration and quality is the mean cosine of the windows to that centroid.
    /// Used by cluster split, where segment-level embeddings are not stored.
    pub fn embed_ranges(
        &self,
        wav_path: &Path,
        ranges: &[Vec<TimeRange>],
    ) -> DiarizeResult<Vec<RangeEmbedding>> {
        if ranges.is_empty() {
            return Err(DiarizeError::Inference(
                "no audio ranges were provided".to_string(),
            ));
        }
        let audio = wav::read_wav(wav_path)?;

        let mut windows_per_range = Vec::with_capacity(ranges.len());
        for range in ranges {
            let mut windows = Vec::new();
            for turn in range {
                windows.extend(turn_windows(
                    turn,
                    self.config.embed_window_ms,
                    self.config.min_embed_ms,
                )?);
            }
            if windows.is_empty() {
                return Err(DiarizeError::Inference(
                    "a split range has no audio windows".to_string(),
                ));
            }
            windows_per_range.push(windows);
        }

        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| DiarizeError::LockPoisoned)?;
        let mut result = Vec::with_capacity(windows_per_range.len());
        for windows in windows_per_range {
            result.push(range_embedding(&mut sessions.embedder, &audio, &windows)?);
        }
        Ok(result)
    }

    /// Recompute short-window attribution for already registered clusters.
    ///
    /// Used to lazily upgrade meetings processed before UX-003: stored
    /// centroids and turns are reused, only the short windows are embedded.
    pub fn attribute_ranges(
        &self,
        wav_path: &Path,
        targets: &[AttributionTarget],
    ) -> DiarizeResult<Vec<AttributionRanges>> {
        if targets.is_empty() {
            return Ok(Vec::new());
        }
        let audio = wav::read_wav(wav_path)?;
        let mut clusters: Vec<Cluster> = targets
            .iter()
            .map(|target| Cluster {
                local_label: target.local_label.clone(),
                turns: target.turns.clone(),
                exclusive_turns: Vec::new(),
                active_turns: Vec::new(),
                speech_ms: target
                    .turns
                    .iter()
                    .map(|turn| turn.end_ms - turn.start_ms)
                    .sum(),
                embedding: target.embedding.clone(),
                dim: target.dim,
                quality: 0.0,
                samples: 0,
            })
            .collect();

        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| DiarizeError::LockPoisoned)?;
        cluster::mark_short_windows(&mut clusters, &audio, &mut sessions.embedder, &self.config)?;
        Ok(clusters
            .into_iter()
            .map(|cluster| AttributionRanges {
                local_label: cluster.local_label,
                exclusive_turns: cluster.exclusive_turns,
                active_turns: cluster.active_turns,
            })
            .collect())
    }
}

/// Split one turn into contiguous embedding windows.
///
/// A turn no longer than `window_ms` becomes one window. Longer turns are
/// divided into `ceil(length / window_ms)` balanced windows so that the last
/// window is never shorter than `min_ms`; a turn that cannot satisfy `min_ms`
/// is rejected instead of being silently emitted as a too-short window.
pub fn turn_windows(
    turn: &TimeRange,
    window_ms: i64,
    min_ms: i64,
) -> DiarizeResult<Vec<TimeRange>> {
    if window_ms <= 0 || min_ms < 0 {
        return Err(DiarizeError::invalid_config(
            "embedding window and minimum window must be positive",
        ));
    }
    if turn.start_ms < 0 || turn.end_ms <= turn.start_ms {
        return Err(DiarizeError::invalid_config(
            "turn ranges must satisfy 0 <= start_ms < end_ms",
        ));
    }

    let length = turn.end_ms - turn.start_ms;
    if length <= window_ms {
        return Ok(vec![*turn]);
    }

    let count = length / window_ms + i64::from(length % window_ms != 0);
    let base = length / count;
    if base < min_ms {
        return Err(DiarizeError::invalid_config(
            "the turn is too short for embedding windows of the minimum length",
        ));
    }

    let extra = length % count;
    let mut windows = Vec::with_capacity(count as usize);
    let mut start = turn.start_ms;
    for index in 0..count {
        let window_length = base + if index < extra { 1 } else { 0 };
        windows.push(TimeRange {
            start_ms: start,
            end_ms: start + window_length,
        });
        start += window_length;
    }
    Ok(windows)
}

fn range_embedding(
    embedder: &mut dyn Embedder,
    audio: &WavAudio,
    windows: &[TimeRange],
) -> DiarizeResult<RangeEmbedding> {
    if windows.is_empty() {
        return Err(DiarizeError::Inference(
            "a split range has no audio windows".to_string(),
        ));
    }
    if audio.sample_rate != SAMPLE_RATE {
        return Err(DiarizeError::UnsupportedAudio(format!(
            "expected {} Hz audio, got {} Hz",
            SAMPLE_RATE, audio.sample_rate
        )));
    }

    let dim = embedder.dim();
    let mut embeddings = Vec::with_capacity(windows.len());
    let mut weights = Vec::with_capacity(windows.len());
    for window in windows {
        let start = ms_to_samples(window.start_ms);
        let end = ms_to_samples(window.end_ms);
        if end <= start || end > audio.samples.len() {
            return Err(DiarizeError::Inference(
                "an audio window is outside the recording".to_string(),
            ));
        }
        let embedding = embedder.embed(&audio.samples_f32(start, end))?;
        if embedding.len() != dim {
            return Err(DiarizeError::ModelMismatch(format!(
                "the embedding model returned {} values, expected {}",
                embedding.len(),
                dim
            )));
        }
        embeddings.push(embedding);
        weights.push((window.end_ms - window.start_ms) as f64);
    }

    let centroid = range_centroid(&embeddings, &weights);
    let norm = centroid
        .iter()
        .map(|value| f64::from(*value) * f64::from(*value))
        .sum::<f64>()
        .sqrt();
    if !norm.is_finite() || norm < 1e-9 {
        return Err(DiarizeError::Inference(
            "the range centroid has a zero norm".to_string(),
        ));
    }

    let mut quality = 0.0_f64;
    for embedding in &embeddings {
        quality += f64::from(range_cosine(embedding, &centroid));
    }
    quality = (quality / embeddings.len() as f64).clamp(0.0, 1.0);

    Ok(RangeEmbedding {
        embedding: centroid,
        dim,
        quality,
        samples: embeddings.len() as i64,
    })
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
