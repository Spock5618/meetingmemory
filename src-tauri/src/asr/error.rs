use thiserror::Error;

/// Errors raised by the ASR adapter.
///
/// Diagnostic messages are sanitized before they reach this type: the
/// endpoint URL and the API key are replaced, and provider bodies are capped.
#[derive(Debug, Error)]
pub enum AsrError {
    #[error("invalid ASR configuration: {0}")]
    InvalidConfig(String),
    #[error("plain HTTP is only allowed for loopback ASR endpoints")]
    InsecureScheme,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("audio file was not found")]
    FileNotFound,
    #[error("audio path is not a regular file")]
    FileNotFile,
    #[error("audio file is empty")]
    FileEmpty,
    #[error("audio file is too large: {size} bytes, limit is {max} bytes")]
    FileTooLarge { size: u64, max: u64 },
    #[error("request to the ASR endpoint failed: {0}")]
    Http(String),
    #[error("request to the ASR endpoint timed out")]
    Timeout,
    #[error("ASR endpoint returned status {status}: {message}")]
    Status { status: u16, message: String },
    #[error("invalid ASR response: {0}")]
    InvalidResponse(String),
    #[error("ASR response is too large (limit {max} bytes)")]
    ResponseTooLarge { max: usize },
    #[error("the ASR endpoint rejected the model-list request")]
    ProbeUnauthorized,
    #[error("the ASR endpoint does not support listing models")]
    ProbeUnsupported,
}

pub type AsrResult<T> = Result<T, AsrError>;

impl AsrError {
    pub fn invalid_config(message: impl Into<String>) -> Self {
        Self::InvalidConfig(message.into())
    }
}
