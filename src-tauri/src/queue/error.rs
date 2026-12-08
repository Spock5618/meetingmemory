use thiserror::Error;

use crate::align::AlignError;
use crate::asr::AsrError;
use crate::asr::LocalAsrError;
use crate::asr::TranscribeError;
use crate::db::DbError;
use crate::diarize::DiarizeError;
use crate::identity::IdentityError;

/// Errors raised by the persistent job queue.
///
/// Messages carry job IDs, meeting IDs and status names only. Transcript text,
/// words, audio paths, model paths, embeddings and personal data never enter
/// an error.
#[derive(Debug, Error)]
pub enum QueueError {
    #[error(transparent)]
    Db(#[from] DbError),
    #[error("meeting not found: {0}")]
    MeetingNotFound(String),
    #[error("meeting cannot be queued while its status is {0}")]
    MeetingNotEnqueueable(&'static str),
    #[error("meeting already has an active job: {0}")]
    JobAlreadyActive(String),
    #[error("job not found: {0}")]
    JobNotFound(i64),
    #[error("job {id} is {status}, expected running")]
    JobNotRunning { id: i64, status: &'static str },
    #[error("job {id} is {status}, expected pending, running or waiting for retry")]
    JobNotCancellable { id: i64, status: &'static str },
    #[error("job {0} was cancelled")]
    JobCancelled(i64),
    #[error("invalid retry policy")]
    InvalidRetryPolicy,
    #[error("invalid timestamp")]
    InvalidTimestamp,
    #[error("job progress must not move backwards")]
    ProgressRegression,
}

pub type QueueResult<T> = Result<T, QueueError>;

impl From<rusqlite::Error> for QueueError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

/// Errors raised while executing one pipeline job.
///
/// The runner stores only the sanitized `Display` form in `jobs.error`, so
/// these variants must stay free of transcript text, paths and PII.
#[derive(Debug, Error)]
pub enum PipelineError {
    #[error(transparent)]
    Queue(#[from] QueueError),
    #[error(transparent)]
    Db(#[from] DbError),
    #[error("meeting not found")]
    MeetingNotFound,
    #[error("meeting has no normalized audio")]
    MissingAudio,
    #[error("normalized audio file is missing")]
    AudioNotFound,
    #[error("ASR is not configured")]
    AsrNotConfigured,
    #[error("diarization is not configured")]
    DiarizerNotConfigured,
    #[error(transparent)]
    Asr(#[from] AsrError),
    #[error(transparent)]
    LocalAsr(#[from] LocalAsrError),
    #[error(transparent)]
    Diarize(#[from] DiarizeError),
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error(transparent)]
    Align(#[from] AlignError),
    #[error("pipeline executor failed: {0}")]
    Executor(String),
}

impl From<TranscribeError> for PipelineError {
    fn from(error: TranscribeError) -> Self {
        match error {
            TranscribeError::Remote(error) => Self::Asr(error),
            TranscribeError::Local(error) => Self::LocalAsr(error),
        }
    }
}

impl PipelineError {
    /// A stable code safe to store in `jobs.error` and localize in the UI.
    pub fn stable_code(&self) -> Option<&'static str> {
        match self {
            Self::LocalAsr(error) => Some(error.code()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asr::LocalAsrError;

    #[test]
    fn local_asr_errors_have_stable_job_codes() {
        let error = PipelineError::LocalAsr(LocalAsrError::ModelMissing);
        assert_eq!(error.stable_code(), Some("asr_model_missing"));
        assert!(error.to_string().contains("local Whisper model"));
        assert!(!error.to_string().contains('/'));
    }
}
