use std::fmt;
use std::path::{Path, PathBuf};

use super::error::{DiarizeError, DiarizeResult};

pub const ENV_SEGMENTATION_MODEL: &str = "MEETINGMEMORY_DIARIZATION_SEGMENTATION_MODEL";
pub const ENV_EMBEDDING_MODEL: &str = "MEETINGMEMORY_DIARIZATION_EMBEDDING_MODEL";
pub const ENV_THREADS: &str = "MEETINGMEMORY_DIARIZATION_THREADS";

pub const SEGMENTATION_MODEL_ID: &str = "pyannote-segmentation-3.0";
pub const EMBEDDING_MODEL_ID: &str = "wespeaker-resnet34-lm";
pub const MODEL_VERSION: &str = "1";

/// Audio format produced by the import pipeline (TASK-008).
pub const SAMPLE_RATE: u32 = 16_000;

const DEFAULT_THREADS: usize = 4;

/// Configuration for the local ONNX diarization pipeline.
///
/// Model paths are local files only: the module never downloads weights or
/// runs inference implicitly. `Debug` prints file names instead of absolute
/// paths so configuration can be logged safely.
#[derive(Clone, PartialEq)]
pub struct DiarizeConfig {
    pub segmentation_model: PathBuf,
    pub embedding_model: PathBuf,
    pub threads: usize,

    /// Segmentation window and hop.
    pub window_ms: i64,
    pub shift_ms: i64,
    /// Global activity grid used to merge overlapping windows.
    pub frame_step_ms: i64,

    /// Activity threshold for a speaker track inside a voting bin.
    pub activity_threshold: f32,
    /// A turn shorter than this is dropped.
    pub min_turn_ms: i64,
    /// Gaps up to this length are closed inside one turn.
    pub max_gap_ms: i64,
    /// A segment is mixed when other tracks are active for more than this
    /// fraction of its duration.
    pub max_overlap_ratio: f32,

    /// Only exclusive segments of at least this length are embedded for
    /// clustering.
    pub min_embed_ms: i64,
    /// Long segments are represented by a centered crop of this length.
    pub embed_window_ms: i64,
    /// Crop used to place short/mixed segments into a cluster.
    pub assign_window_ms: i64,
    /// Minimum cosine for the fallback assignment; below it the segment is
    /// labelled `SPK_UNKNOWN`.
    pub assign_threshold: f32,
    /// AHC average-linkage cosine distance threshold.
    pub cluster_threshold: f32,

    /// UX-003 short windows used to keep clean ranges and word attribution.
    /// A window this long is embedded and compared with cluster centroids.
    pub clean_window_ms: i64,
    /// Step between short windows inside a turn.
    pub clean_hop_ms: i64,
    /// Speech is kept this far from a turn edge so a window never mixes with
    /// the neighbouring segment.
    pub clean_edge_ms: i64,
    /// A clean range must be at least this long to be useful.
    pub clean_min_ms: i64,
    /// Minimal cosine to the best centroid for the window to count as speech.
    pub clean_min_score: f32,
    /// Minimal lead of the best centroid over the second one for the window to
    /// be exclusive to that cluster.
    pub clean_margin: f32,
    /// Two close centroids above this margin are treated as overlapping speech.
    pub overlap_margin: f32,

    pub segmentation_model_id: String,
    pub embedding_model_id: String,
    pub model_version: String,
}

impl DiarizeConfig {
    /// Build a configuration with the spike defaults from ADR 0001.
    pub fn new(
        segmentation_model: impl Into<PathBuf>,
        embedding_model: impl Into<PathBuf>,
    ) -> Self {
        Self {
            segmentation_model: segmentation_model.into(),
            embedding_model: embedding_model.into(),
            threads: DEFAULT_THREADS,
            window_ms: 10_000,
            shift_ms: 1_000,
            frame_step_ms: 10,
            activity_threshold: 0.5,
            min_turn_ms: 300,
            max_gap_ms: 500,
            max_overlap_ratio: 0.2,
            min_embed_ms: 800,
            embed_window_ms: 10_000,
            assign_window_ms: 5_000,
            assign_threshold: 0.5,
            cluster_threshold: 0.5,
            clean_window_ms: 2_000,
            clean_hop_ms: 1_000,
            clean_edge_ms: 200,
            clean_min_ms: 1_500,
            clean_min_score: 0.60,
            clean_margin: 0.20,
            overlap_margin: 0.10,
            segmentation_model_id: SEGMENTATION_MODEL_ID.to_string(),
            embedding_model_id: EMBEDDING_MODEL_ID.to_string(),
            model_version: MODEL_VERSION.to_string(),
        }
    }

    pub fn with_threads(mut self, threads: usize) -> Self {
        self.threads = threads;
        self
    }

    /// Build a configuration from environment variables.
    ///
    /// Returns `Ok(None)` when neither model variable is set: the application
    /// starts without a diarizer. A partially configured pair is an error.
    pub fn from_env() -> DiarizeResult<Option<Self>> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    pub(crate) fn from_lookup(
        lookup: impl Fn(&str) -> Option<String>,
    ) -> DiarizeResult<Option<Self>> {
        let value = |name: &str| {
            lookup(name)
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        let segmentation = value(ENV_SEGMENTATION_MODEL);
        let embedding = value(ENV_EMBEDDING_MODEL);

        match (segmentation, embedding) {
            (None, None) => Ok(None),
            (Some(_), None) => Err(DiarizeError::invalid_config(format!(
                "{ENV_SEGMENTATION_MODEL} is set but {ENV_EMBEDDING_MODEL} is missing"
            ))),
            (None, Some(_)) => Err(DiarizeError::invalid_config(format!(
                "{ENV_EMBEDDING_MODEL} is set but {ENV_SEGMENTATION_MODEL} is missing"
            ))),
            (Some(segmentation), Some(embedding)) => {
                let threads = match value(ENV_THREADS) {
                    Some(value) => value.parse::<usize>().map_err(|_| {
                        DiarizeError::invalid_config(format!(
                            "{ENV_THREADS} must be a positive integer"
                        ))
                    })?,
                    None => DEFAULT_THREADS,
                };

                let config = Self::new(segmentation, embedding).with_threads(threads);
                config.validate()?;
                Ok(Some(config))
            }
        }
    }

    pub fn validate(&self) -> DiarizeResult<()> {
        if self.segmentation_model.as_os_str().is_empty()
            || self.embedding_model.as_os_str().is_empty()
        {
            return Err(DiarizeError::invalid_config(
                "both model paths must be non-empty",
            ));
        }
        if self.thresholds_invalid() {
            return Err(DiarizeError::invalid_config(
                "threads and timing parameters are out of range",
            ));
        }
        if !unit(self.activity_threshold)
            || !unit(self.max_overlap_ratio)
            || !unit(self.assign_threshold)
            || !unit(self.clean_min_score)
            || !unit(self.clean_margin)
            || !unit(self.overlap_margin)
        {
            return Err(DiarizeError::invalid_config(
                "activity, overlap and assignment thresholds must be between 0.0 and 1.0",
            ));
        }
        if self.clean_window_ms <= 0
            || self.clean_hop_ms <= 0
            || self.clean_hop_ms > self.clean_window_ms
            || self.clean_edge_ms < 0
            || self.clean_min_ms <= 0
            || self.clean_min_ms > self.clean_window_ms
        {
            return Err(DiarizeError::invalid_config(
                "clean window timings are out of range",
            ));
        }
        if !(0.0..=2.0).contains(&self.cluster_threshold) {
            return Err(DiarizeError::invalid_config(
                "cluster_threshold must be a cosine distance between 0.0 and 2.0",
            ));
        }
        if self.segmentation_model_id.trim().is_empty()
            || self.embedding_model_id.trim().is_empty()
            || self.model_version.trim().is_empty()
        {
            return Err(DiarizeError::invalid_config(
                "model identifiers must be non-empty",
            ));
        }
        Ok(())
    }

    fn thresholds_invalid(&self) -> bool {
        self.threads == 0
            || self.threads > 64
            || self.window_ms <= 0
            || self.shift_ms <= 0
            || self.shift_ms > self.window_ms
            || self.frame_step_ms <= 0
            || self.min_turn_ms < 0
            || self.max_gap_ms < 0
            || self.min_embed_ms < 0
            || self.embed_window_ms <= 0
            || self.assign_window_ms <= 0
    }

    pub(crate) fn segmentation_name(&self) -> String {
        file_name(&self.segmentation_model)
    }

    pub(crate) fn embedding_name(&self) -> String {
        file_name(&self.embedding_model)
    }
}

impl fmt::Debug for DiarizeConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiarizeConfig")
            .field("segmentation_model", &self.segmentation_name())
            .field("embedding_model", &self.embedding_name())
            .field("threads", &self.threads)
            .field("window_ms", &self.window_ms)
            .field("shift_ms", &self.shift_ms)
            .field("frame_step_ms", &self.frame_step_ms)
            .field("activity_threshold", &self.activity_threshold)
            .field("min_turn_ms", &self.min_turn_ms)
            .field("max_gap_ms", &self.max_gap_ms)
            .field("max_overlap_ratio", &self.max_overlap_ratio)
            .field("min_embed_ms", &self.min_embed_ms)
            .field("embed_window_ms", &self.embed_window_ms)
            .field("assign_window_ms", &self.assign_window_ms)
            .field("assign_threshold", &self.assign_threshold)
            .field("cluster_threshold", &self.cluster_threshold)
            .field("clean_window_ms", &self.clean_window_ms)
            .field("clean_hop_ms", &self.clean_hop_ms)
            .field("clean_edge_ms", &self.clean_edge_ms)
            .field("clean_min_ms", &self.clean_min_ms)
            .field("clean_min_score", &self.clean_min_score)
            .field("clean_margin", &self.clean_margin)
            .field("overlap_margin", &self.overlap_margin)
            .field("segmentation_model_id", &self.segmentation_model_id)
            .field("embedding_model_id", &self.embedding_model_id)
            .field("model_version", &self.model_version)
            .finish()
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "<path>".to_string())
}

fn unit(value: f32) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}
