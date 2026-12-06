use thiserror::Error;

use crate::db::DbError;
use crate::identity::migration::MigrationError;

/// Errors raised by the settings layer.
///
/// Variants intentionally carry no URL, key, path or embedding. The command
/// layer maps them to stable codes; the UI supplies localized text.
#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("the ASR endpoint URL is invalid")]
    InvalidAsrUrl,
    #[error("the ASR model is invalid")]
    InvalidAsrModel,
    #[error("the transcription language is invalid")]
    InvalidLanguage,
    #[error("the retention value is invalid")]
    InvalidRetention,
    #[error("the identity settings are invalid")]
    InvalidIdentitySettings,
    #[error("the operating system secret store is unavailable")]
    SecretStoreUnavailable,
    #[error("the ASR client could not be built")]
    AsrBuildFailed,
    #[error("the local Whisper engine is missing")]
    AsrEngineMissing,
    #[error("the local Whisper model is missing")]
    AsrModelMissing,
    #[error("the local Whisper model is corrupt")]
    AsrModelCorrupt,
    #[error("the embedding model is unavailable")]
    ModelUnavailable,
    #[error("the embedding model is not installed")]
    ModelNotInstalled,
    #[error("the embedding model is incompatible")]
    ModelIncompatible,
    #[error("a model migration is already running")]
    MigrationBusy,
    #[error("the model migration failed")]
    MigrationFailed,
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<MigrationError> for SettingsError {
    fn from(error: MigrationError) -> Self {
        match error {
            MigrationError::AlreadyActive => SettingsError::MigrationFailed,
            MigrationError::Busy => SettingsError::MigrationBusy,
            MigrationError::TargetUnavailable => SettingsError::ModelUnavailable,
            MigrationError::TargetNotInstalled => SettingsError::ModelNotInstalled,
            MigrationError::Incompatible => SettingsError::ModelIncompatible,
            MigrationError::Db(error) => SettingsError::Db(error),
            MigrationError::Inference | MigrationError::InvalidInput => {
                SettingsError::MigrationFailed
            }
        }
    }
}

pub type SettingsResult<T> = Result<T, SettingsError>;
