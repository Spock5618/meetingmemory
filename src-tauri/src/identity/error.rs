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
    #[error("the meeting is being processed and cannot be edited")]
    MeetingBusy,
    #[error("meeting speaker cluster not found")]
    ClusterNotFound,
    #[error("the speaker clusters belong to incompatible embedding models")]
    ModelMismatch,
    #[error("the speaker clusters cannot be merged")]
    ClusterNotMergeable,
    #[error("the speaker cluster turns overlap")]
    TurnsOverlap,
    #[error("the split ranges are invalid")]
    InvalidSplitRanges,
    #[error("the speaker cluster is not linked to a person")]
    SpeakerNotLinked,
    #[error("the speaker cluster changed while it was being edited")]
    SpeakerChanged,
    #[error("meeting speaker cluster cannot be changed in its current status")]
    ClusterNotAssignable,
    #[error("person not found")]
    PersonNotFound,
    #[error("person is deleted or merged")]
    PersonUnavailable,
    #[error("no compatible active voice profile is available")]
    ProfileUnavailable,
    #[error("the source and target person are the same")]
    SamePerson,
    #[error("this cluster already recorded a voice profile")]
    ProfileAlreadyRecorded,
    #[error("this cluster cannot add a voice profile")]
    ProfileNotEligible,
    #[error("name is invalid")]
    InvalidName,
    #[error("alias is invalid")]
    InvalidAlias,
    #[error("notes are invalid")]
    InvalidNotes,
    #[error("color is invalid")]
    InvalidColor,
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
