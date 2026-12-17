//! Persistent background job queue for the local processing pipeline.
//!
//! Jobs live in SQLite (`jobs`), survive restarts, report coarse stage
//! progress, retry with exponential backoff, and can be cancelled between
//! pipeline stages. The queue itself is synchronous and has no Tauri commands;
//! a future UI task can start a worker thread and call `run_next`.

mod error;
mod lifecycle;
mod pipeline;
mod runner;
pub(crate) mod time;

#[cfg(test)]
mod tests;

pub use error::{PipelineError, QueueError, QueueResult};
pub use lifecycle::{
    FailureOutcome, cancel, claim_next, complete, enqueue, fail, recover_interrupted, reprocess,
    stage,
};
pub use pipeline::{LocalPipeline, PipelineExecutor, PipelineOutput};
pub use runner::{RunOutcome, run_next};
pub use time::{add_ms, format_rfc3339_ms, now_rfc3339, parse_rfc3339_ms};

/// Job type used for the end-to-end meeting pipeline.
pub const JOB_TYPE_PIPELINE: &str = "pipeline";
/// Default number of started runs, including the first one.
pub const DEFAULT_MAX_ATTEMPTS: i64 = 3;
/// Default first retry delay.
pub const DEFAULT_RETRY_BASE_DELAY_MS: i64 = 30_000;
/// Default retry delay ceiling.
pub const DEFAULT_RETRY_MAX_DELAY_MS: i64 = 30 * 60 * 1_000;

/// Coarse progress checkpoints of the processing pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelineStage {
    Preparing,
    Transcribing,
    Diarizing,
    Matching,
    Aligning,
}

impl PipelineStage {
    /// Job progress at the start of the stage.
    pub const fn progress(self) -> f64 {
        match self {
            Self::Preparing => 0.00,
            Self::Transcribing => 0.05,
            Self::Diarizing => 0.45,
            Self::Matching => 0.80,
            Self::Aligning => 0.90,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Preparing => "preparing",
            Self::Transcribing => "transcribing",
            Self::Diarizing => "diarizing",
            Self::Matching => "matching",
            Self::Aligning => "aligning",
        }
    }
}

/// Retry budget and exponential backoff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    pub max_attempts: i64,
    pub base_delay_ms: i64,
    pub max_delay_ms: i64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: DEFAULT_MAX_ATTEMPTS,
            base_delay_ms: DEFAULT_RETRY_BASE_DELAY_MS,
            max_delay_ms: DEFAULT_RETRY_MAX_DELAY_MS,
        }
    }
}

impl RetryPolicy {
    pub fn validate(self) -> QueueResult<()> {
        if self.max_attempts < 1 || self.base_delay_ms < 0 || self.max_delay_ms < self.base_delay_ms
        {
            return Err(QueueError::InvalidRetryPolicy);
        }
        Ok(())
    }

    /// Delay before the next attempt after `attempts` started runs.
    pub fn delay_ms(self, attempts: i64) -> i64 {
        let exponent = attempts.saturating_sub(1).clamp(0, 20) as u32;
        let factor = 1_i64.checked_shl(exponent).unwrap_or(i64::MAX);
        self.base_delay_ms
            .saturating_mul(factor)
            .min(self.max_delay_ms)
    }
}
