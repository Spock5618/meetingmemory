use thiserror::Error;

/// Errors raised by the local audio import pipeline.
///
/// Diagnostic messages from ffmpeg/ffprobe are sanitized before they reach
/// this type, so absolute source/output paths are not carried around.
#[derive(Debug, Error)]
pub enum AudioError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("invalid meeting id: {0}")]
    InvalidMeetingId(String),
    #[error("source file was not found")]
    SourceNotFound,
    #[error("source path is not a regular file")]
    SourceNotFile,
    #[error("source file is empty")]
    SourceEmpty,
    #[error(
        "{tool} is not available; install ffmpeg, add it to PATH, or set MEETINGMEMORY_FFMPEG/MEETINGMEMORY_FFPROBE"
    )]
    ToolMissing { tool: &'static str },
    #[error("ffprobe could not read the media: {details}")]
    ProbeFailed { details: String },
    #[error("the source has no audio stream")]
    NoAudioStream,
    #[error("the media duration is missing or invalid")]
    DurationUnavailable,
    #[error("{tool} failed with status {code:?}: {details}")]
    ToolFailed {
        tool: &'static str,
        code: Option<i32>,
        details: String,
    },
    #[error("meeting {meeting_id} already has a normalized audio file")]
    OutputExists { meeting_id: String },
    #[error("normalized audio is invalid: {details}")]
    InvalidOutput { details: String },
}

pub type AudioResult<T> = Result<T, AudioError>;

impl AudioError {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::InvalidInput(message.into())
    }
}
