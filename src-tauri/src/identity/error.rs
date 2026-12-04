use thiserror::Error;

use crate::db::DbError;

/// Errors raised by the local identity layer.
///
/// Messages are intentionally free of embeddings, raw vectors, absolute paths
/// and personal data. The UI maps them to localized messages in a later task.
#[derive(Debug, Error)]
pub enum IdentityError {
    #[error(transparent)]
    Db(#[from] DbError),
    #[error("meeting not found")]
    MeetingNotFound,
    #[error("meeting already has registered speaker clusters")]
    MeetingAlreadyRegistered,
    #[error("the registry has profiles but no active embedding model")]
    ActiveModelMissing,
    #[error("invalid diarization: {0}")]
    InvalidDiarization(String),
    #[error("invalid identity data: {0}")]
    InvalidData(String),
}

impl IdentityError {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::InvalidData(message.into())
    }
}

pub type IdentityResult<T> = Result<T, IdentityError>;
