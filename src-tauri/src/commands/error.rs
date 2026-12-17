//! Stable command-error codes for the WebView.
//!
//! The UI translates `UiErrorCode` values through i18n. Messages from
//! `AudioError`, `QueueError`, `DbError`, and `RetentionError` are never sent to
//! the frontend because they can contain paths, IDs, or technical detail.

use serde::Serialize;

use crate::asr::AsrError;
use crate::audio::AudioError;
use crate::db::DbError;
use crate::export::ExportError;
use crate::identity::IdentityError;
use crate::identity::migration::MigrationError;
use crate::queue::QueueError;
use crate::retention::RetentionError;
use crate::settings::SettingsError;
use crate::settings::models_download::ModelDownloadError;

/// Stable `snake_case` code returned by every command.
///
/// `asr_*` variants are also stored as strings in `jobs.error`; the meeting
/// card matches those strings against the same i18n key instead of receiving
/// the raw English `Display` text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UiErrorCode {
    InvalidMeetingId,
    MeetingNotFound,
    MeetingNotStartable,
    MeetingAudioMissing,
    JobAlreadyActive,
    JobInProgress,
    JobNotCancellable,
    AsrNotConfigured,
    AsrEngineMissing,
    AsrEngineFailed,
    AsrTimeout,
    AsrCancelled,
    AsrAudioInvalid,
    AsrModelMissing,
    AsrModelCorrupt,
    AsrModelAlreadyInstalled,
    AsrModelNotDownloadable,
    AsrModelInProgress,
    AsrModelDownloadCancelled,
    AsrModelDownloadFailed,
    DiarizerNotConfigured,
    SourceNotFound,
    SourceNotFile,
    SourceEmpty,
    AudioToolMissing,
    InvalidAudio,
    AudioImportFailed,
    SpeakerNotFound,
    SpeakerNotAssignable,
    MeetingBusy,
    MeetingNotReady,
    ExportDirectoryInvalid,
    ExportWriteFailed,
    ExportInconsistent,
    ExportDirMissing,
    ExportDirUnwritable,
    ExportFailed,
    InvalidExportSettings,
    ImportDirMissing,
    ImportDirUnreadable,
    WatchFileChanged,
    WatchFileOutsideFolder,
    WatchFileNotNew,
    SpeakerNotMergeable,
    SpeakerTurnsOverlap,
    InvalidSplitRanges,
    SpeakerNotLinked,
    SpeakerChanged,
    ModelMismatch,
    SplitAudioUnavailable,
    SplitFailed,
    PersonNotFound,
    PersonUnavailable,
    VoiceProfileMissing,
    IdentityNotReady,
    InvalidName,
    InvalidAlias,
    InvalidColor,
    InvalidNotes,
    SamePerson,
    ProfileAlreadyRecorded,
    ProfileNotEligible,
    InvalidAsrConfig,
    AsrConsentRequired,
    AsrProbeFailed,
    AsrProbeUnauthorized,
    AsrProbeUnsupported,
    SecretStoreUnavailable,
    ModelUnavailable,
    ModelNotInstalled,
    ModelIncompatible,
    ModelMigrationBusy,
    ModelMigrationFailed,
    InvalidRetentionDays,
    InvalidIdentitySettings,
    ModelAlreadyActive,
    ModelAlreadyInstalled,
    ModelNotDownloadable,
    ModelDownloadInProgress,
    ModelDownloadCancelled,
    ModelDownloadFailed,
    ModelChecksumMismatch,
    DatabaseError,
    InternalError,
}

/// Serialized command error: exactly one field, no payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UiError {
    pub code: UiErrorCode,
}

impl UiError {
    pub const fn new(code: UiErrorCode) -> Self {
        Self { code }
    }

    pub const fn internal() -> Self {
        Self::new(UiErrorCode::InternalError)
    }

    pub fn from_audio(error: AudioError) -> Self {
        let code = match error {
            AudioError::SourceNotFound => UiErrorCode::SourceNotFound,
            AudioError::SourceNotFile => UiErrorCode::SourceNotFile,
            AudioError::SourceEmpty => UiErrorCode::SourceEmpty,
            AudioError::ToolMissing { .. } => UiErrorCode::AudioToolMissing,
            AudioError::ProbeFailed { .. }
            | AudioError::NoAudioStream
            | AudioError::DurationUnavailable
            | AudioError::InvalidOutput { .. }
            | AudioError::ToolFailed { .. } => UiErrorCode::InvalidAudio,
            AudioError::Io(_)
            | AudioError::Json(_)
            | AudioError::InvalidInput(_)
            | AudioError::InvalidMeetingId(_)
            | AudioError::OutputExists { .. } => UiErrorCode::AudioImportFailed,
        };
        Self::new(code)
    }

    pub fn from_queue(error: QueueError) -> Self {
        let code = match error {
            QueueError::MeetingNotFound(_) => UiErrorCode::MeetingNotFound,
            QueueError::MeetingNotEnqueueable(_) => UiErrorCode::MeetingNotStartable,
            QueueError::JobAlreadyActive(_) => UiErrorCode::JobAlreadyActive,
            QueueError::JobNotCancellable { .. } => UiErrorCode::JobNotCancellable,
            QueueError::Db(_) => UiErrorCode::DatabaseError,
            QueueError::JobNotFound(_)
            | QueueError::JobNotRunning { .. }
            | QueueError::JobCancelled(_)
            | QueueError::InvalidRetryPolicy
            | QueueError::InvalidTimestamp
            | QueueError::ProgressRegression => UiErrorCode::InternalError,
        };
        Self::new(code)
    }

    pub fn from_identity(error: IdentityError) -> Self {
        let code = match error {
            IdentityError::ClusterNotFound => UiErrorCode::SpeakerNotFound,
            IdentityError::ClusterNotAssignable => UiErrorCode::SpeakerNotAssignable,
            IdentityError::MeetingBusy => UiErrorCode::MeetingBusy,
            IdentityError::ClusterNotMergeable => UiErrorCode::SpeakerNotMergeable,
            IdentityError::TurnsOverlap => UiErrorCode::SpeakerTurnsOverlap,
            IdentityError::InvalidSplitRanges => UiErrorCode::InvalidSplitRanges,
            IdentityError::SpeakerNotLinked => UiErrorCode::SpeakerNotLinked,
            IdentityError::SpeakerChanged => UiErrorCode::SpeakerChanged,
            IdentityError::ModelMismatch => UiErrorCode::ModelMismatch,
            IdentityError::PersonNotFound => UiErrorCode::PersonNotFound,
            IdentityError::PersonUnavailable => UiErrorCode::PersonUnavailable,
            IdentityError::ProfileUnavailable => UiErrorCode::VoiceProfileMissing,
            IdentityError::SamePerson => UiErrorCode::SamePerson,
            IdentityError::ProfileAlreadyRecorded => UiErrorCode::ProfileAlreadyRecorded,
            IdentityError::ProfileNotEligible => UiErrorCode::ProfileNotEligible,
            IdentityError::InvalidName => UiErrorCode::InvalidName,
            IdentityError::InvalidAlias => UiErrorCode::InvalidAlias,
            IdentityError::InvalidNotes => UiErrorCode::InvalidNotes,
            IdentityError::InvalidColor => UiErrorCode::InvalidColor,
            IdentityError::ActiveModelMissing => UiErrorCode::IdentityNotReady,
            IdentityError::Db(_) => UiErrorCode::DatabaseError,
            IdentityError::MeetingNotFound
            | IdentityError::MeetingAlreadyRegistered
            | IdentityError::InvalidDiarization(_)
            | IdentityError::InvalidData(_) => UiErrorCode::InternalError,
        };
        Self::new(code)
    }

    pub fn from_retention(error: RetentionError) -> Self {
        let code = match error {
            RetentionError::Db(_) => UiErrorCode::DatabaseError,
            RetentionError::InvalidTimestamp
            | RetentionError::InvalidRetentionDays(_)
            | RetentionError::InvalidMeetingId
            | RetentionError::FileIo => UiErrorCode::InternalError,
        };
        Self::new(code)
    }

    /// Map a metadata-only model-list probe to stable codes.
    ///
    /// Provider diagnostics and the endpoint URL are dropped: the UI only ever
    /// sees the code and supplies localized instructions.
    pub fn from_asr_probe(error: AsrError) -> Self {
        let code = match error {
            AsrError::InvalidConfig(_) | AsrError::InsecureScheme => UiErrorCode::InvalidAsrConfig,
            AsrError::ProbeUnauthorized => UiErrorCode::AsrProbeUnauthorized,
            AsrError::ProbeUnsupported => UiErrorCode::AsrProbeUnsupported,
            AsrError::Io(_)
            | AsrError::Json(_)
            | AsrError::FileNotFound
            | AsrError::FileNotFile
            | AsrError::FileEmpty
            | AsrError::FileTooLarge { .. }
            | AsrError::Http(_)
            | AsrError::Timeout
            | AsrError::Status { .. }
            | AsrError::InvalidResponse(_)
            | AsrError::ResponseTooLarge { .. } => UiErrorCode::AsrProbeFailed,
        };
        Self::new(code)
    }

    pub fn from_settings(error: SettingsError) -> Self {
        let code = match error {
            SettingsError::InvalidAsrUrl
            | SettingsError::InvalidAsrModel
            | SettingsError::InvalidLanguage
            | SettingsError::AsrBuildFailed => UiErrorCode::InvalidAsrConfig,
            SettingsError::AsrEngineMissing => UiErrorCode::AsrEngineMissing,
            SettingsError::AsrModelMissing => UiErrorCode::AsrModelMissing,
            SettingsError::AsrModelCorrupt => UiErrorCode::AsrModelCorrupt,
            SettingsError::InvalidRetention => UiErrorCode::InvalidRetentionDays,
            SettingsError::InvalidIdentitySettings => UiErrorCode::InvalidIdentitySettings,
            SettingsError::SecretStoreUnavailable => UiErrorCode::SecretStoreUnavailable,
            SettingsError::ModelUnavailable => UiErrorCode::ModelUnavailable,
            SettingsError::ModelNotInstalled => UiErrorCode::ModelNotInstalled,
            SettingsError::ModelIncompatible => UiErrorCode::ModelIncompatible,
            SettingsError::MigrationBusy => UiErrorCode::ModelMigrationBusy,
            SettingsError::MigrationFailed => UiErrorCode::ModelMigrationFailed,
            SettingsError::Db(_) => UiErrorCode::DatabaseError,
        };
        Self::new(code)
    }

    /// Optional model downloads expose only stable codes; URLs and paths stay
    /// inside Rust.
    pub fn from_model_download(error: ModelDownloadError) -> Self {
        let code = match error {
            ModelDownloadError::AlreadyInstalled => UiErrorCode::ModelAlreadyInstalled,
            ModelDownloadError::NotDownloadable => UiErrorCode::ModelNotDownloadable,
            ModelDownloadError::InProgress => UiErrorCode::ModelDownloadInProgress,
            ModelDownloadError::Cancelled => UiErrorCode::ModelDownloadCancelled,
            ModelDownloadError::ChecksumMismatch => UiErrorCode::ModelChecksumMismatch,
            ModelDownloadError::Failed => UiErrorCode::ModelDownloadFailed,
        };
        Self::new(code)
    }

    pub fn from_asr_model_download(error: ModelDownloadError) -> Self {
        let code = match error {
            ModelDownloadError::AlreadyInstalled => UiErrorCode::AsrModelAlreadyInstalled,
            ModelDownloadError::NotDownloadable => UiErrorCode::AsrModelNotDownloadable,
            ModelDownloadError::InProgress => UiErrorCode::AsrModelInProgress,
            ModelDownloadError::Cancelled => UiErrorCode::AsrModelDownloadCancelled,
            ModelDownloadError::ChecksumMismatch => UiErrorCode::AsrModelCorrupt,
            ModelDownloadError::Failed => UiErrorCode::AsrModelDownloadFailed,
        };
        Self::new(code)
    }

    pub fn from_migration(error: MigrationError) -> Self {
        let code = match error {
            MigrationError::AlreadyActive => UiErrorCode::ModelAlreadyActive,
            MigrationError::Busy => UiErrorCode::ModelMigrationBusy,
            MigrationError::TargetUnavailable => UiErrorCode::ModelUnavailable,
            MigrationError::TargetNotInstalled => UiErrorCode::ModelNotInstalled,
            MigrationError::Incompatible => UiErrorCode::ModelIncompatible,
            MigrationError::Inference | MigrationError::InvalidInput => {
                UiErrorCode::ModelMigrationFailed
            }
            MigrationError::Db(_) => UiErrorCode::DatabaseError,
        };
        Self::new(code)
    }

    pub fn from_export(error: ExportError) -> Self {
        let code = match error {
            ExportError::MeetingNotFound => UiErrorCode::MeetingNotFound,
            ExportError::MeetingBusy => UiErrorCode::MeetingBusy,
            ExportError::MeetingNotReady => UiErrorCode::MeetingNotReady,
            ExportError::Inconsistent(_) => UiErrorCode::ExportInconsistent,
            ExportError::InvalidDirectory => UiErrorCode::ExportDirectoryInvalid,
            ExportError::WriteFailed => UiErrorCode::ExportWriteFailed,
            ExportError::Db(_) => UiErrorCode::DatabaseError,
        };
        Self::new(code)
    }

    pub fn from_auto_export(error: crate::export::AutoExportError) -> Self {
        let code = match error {
            crate::export::AutoExportError::DirMissing => UiErrorCode::ExportDirMissing,
            crate::export::AutoExportError::DirUnwritable => UiErrorCode::ExportDirUnwritable,
            crate::export::AutoExportError::Failed => UiErrorCode::ExportFailed,
        };
        Self::new(code)
    }

    /// Map watched-folder errors to stable codes; paths stay in Rust.
    pub fn from_watch(error: crate::watch::WatchError) -> Self {
        let code = match error {
            crate::watch::WatchError::DirMissing => UiErrorCode::ImportDirMissing,
            crate::watch::WatchError::DirUnreadable => UiErrorCode::ImportDirUnreadable,
            crate::watch::WatchError::FileMissing => UiErrorCode::SourceNotFound,
            crate::watch::WatchError::FileNotRegular => UiErrorCode::SourceNotFile,
            crate::watch::WatchError::FileChanged => UiErrorCode::WatchFileChanged,
            crate::watch::WatchError::FileOutsideFolder => UiErrorCode::WatchFileOutsideFolder,
            crate::watch::WatchError::FileNotNew => UiErrorCode::WatchFileNotNew,
            crate::watch::WatchError::Io(_) => UiErrorCode::InternalError,
        };
        Self::new(code)
    }

    /// Serialized snake_case code for DTO fields that carry a safe code.
    pub fn code_string(&self) -> String {
        serde_json::to_value(self.code)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_else(|| "internal_error".to_string())
    }
}

impl From<DbError> for UiError {
    fn from(_: DbError) -> Self {
        Self::new(UiErrorCode::DatabaseError)
    }
}

impl From<AudioError> for UiError {
    fn from(error: AudioError) -> Self {
        Self::from_audio(error)
    }
}

impl From<QueueError> for UiError {
    fn from(error: QueueError) -> Self {
        Self::from_queue(error)
    }
}

impl From<RetentionError> for UiError {
    fn from(error: RetentionError) -> Self {
        Self::from_retention(error)
    }
}

impl From<ExportError> for UiError {
    fn from(error: ExportError) -> Self {
        Self::from_export(error)
    }
}

impl From<crate::export::AutoExportError> for UiError {
    fn from(error: crate::export::AutoExportError) -> Self {
        Self::from_auto_export(error)
    }
}

impl From<crate::identity::IdentityError> for UiError {
    fn from(error: crate::identity::IdentityError) -> Self {
        Self::from_identity(error)
    }
}

impl From<crate::align::AlignError> for UiError {
    fn from(_: crate::align::AlignError) -> Self {
        Self::internal()
    }
}
