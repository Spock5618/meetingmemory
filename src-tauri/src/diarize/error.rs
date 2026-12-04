use thiserror::Error;

/// Errors raised by the local diarization pipeline.
///
/// Diagnostic messages are sanitized before they reach this type: model and
/// audio paths are replaced with `<path>`, and embeddings are never carried in
/// an error.
#[derive(Debug, Error)]
pub enum DiarizeError {
    #[error("invalid diarization configuration: {0}")]
    InvalidConfig(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("ONNX Runtime initialization failed: {0}")]
    OrtInit(String),
    #[error("could not load an ONNX model: {0}")]
    ModelLoad(String),
    #[error("the diarization model returned invalid data: {0}")]
    ModelMismatch(String),
    #[error("audio file was not found")]
    FileNotFound,
    #[error("audio path is not a regular file")]
    FileNotFile,
    #[error("audio file is empty")]
    FileEmpty,
    #[error("invalid WAV file: {0}")]
    InvalidWav(String),
    #[error("unsupported audio: {0}")]
    UnsupportedAudio(String),
    #[error("audio is too short for feature extraction")]
    TooShort,
    #[error("inference failed: {0}")]
    Inference(String),
    #[error("diarization session lock is poisoned")]
    LockPoisoned,
}

pub type DiarizeResult<T> = Result<T, DiarizeError>;

impl DiarizeError {
    pub fn invalid_config(message: impl Into<String>) -> Self {
        Self::InvalidConfig(message.into())
    }
}

/// Remove known paths and control characters from a diagnostic message.
pub(crate) fn sanitize_message(
    message: impl AsRef<str>,
    paths: impl IntoIterator<Item = std::path::PathBuf>,
) -> String {
    let mut text = message.as_ref().to_string();
    for path in paths {
        let display = path.to_string_lossy();
        if !display.is_empty() {
            text = text.replace(display.as_ref(), "<path>");
        }
    }
    text.retain(|character| !character.is_control());
    const LIMIT: usize = 400;
    if text.chars().count() > LIMIT {
        text = text.chars().take(LIMIT).collect();
    }
    text
}
