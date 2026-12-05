use thiserror::Error;

use crate::db::DbError;

/// Errors raised by the local audio retention layer.
///
/// Messages carry no absolute paths, transcript text, embeddings, or personal
/// data. Per-file failures are counted in `CleanupReport` and never interrupt
/// the rest of the cleanup run.
#[derive(Debug, Error)]
pub enum RetentionError {
    #[error(transparent)]
    Db(#[from] DbError),
    #[error("invalid timestamp")]
    InvalidTimestamp,
    #[error("audio retention days must be between 0 and 3650: {0}")]
    InvalidRetentionDays(u32),
    #[error("invalid meeting id")]
    InvalidMeetingId,
    #[error("audio file operation failed")]
    FileIo,
}

pub type RetentionResult<T> = Result<T, RetentionError>;
