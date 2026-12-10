//! Errors for voice-example slicing and storage.
//!
//! `Display` is deliberately stable and path-free: pipeline failures are logged
//! without absolute paths, meeting IDs or PII.

use thiserror::Error;

use crate::db::DbError;

#[derive(Debug, Error)]
pub enum VoiceExamplesError {
    #[error("voice example database operation failed")]
    Db(#[from] DbError),
    #[error("voice example file operation failed")]
    Io(#[from] std::io::Error),
    #[error("voice example audio is invalid")]
    Audio(#[from] hound::Error),
    #[error("voice example manifest is invalid")]
    InvalidManifest,
    #[error("person ID is invalid")]
    InvalidPersonId,
    #[error("meeting ID is invalid")]
    InvalidMeetingId,
    #[error("voice example was not found")]
    ExampleNotFound,
    #[error("voice example path is not safe")]
    UnsafePath,
}

impl VoiceExamplesError {
    /// Stable diagnostic code for logs; never contains a path or an ID.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Db(_) => "voice_examples_db",
            Self::Io(_) => "voice_examples_io",
            Self::Audio(_) => "voice_examples_audio",
            Self::InvalidManifest => "voice_examples_manifest",
            Self::InvalidPersonId => "voice_examples_person_id",
            Self::InvalidMeetingId => "voice_examples_meeting_id",
            Self::ExampleNotFound => "voice_examples_not_found",
            Self::UnsafePath => "voice_examples_unsafe_path",
        }
    }
}

pub type VoiceExamplesResult<T> = Result<T, VoiceExamplesError>;
