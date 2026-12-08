pub mod catalog;
mod client;
mod config;
mod error;
pub mod local;
mod probe;
mod transcriber;
mod wire;

#[cfg(test)]
mod tests;

pub use catalog::LOCAL_PROVIDER;
pub use client::AsrClient;
pub(crate) use client::install_crypto_provider;
pub use config::{
    AsrConfig, ENV_API_KEY, ENV_LANGUAGE, ENV_MODEL, ENV_PROVIDER, ENV_URL, is_loopback_url,
};
pub use error::{AsrError, AsrResult};
pub use local::{CancelFlag, ENV_WHISPER, LocalAsrClient, LocalAsrConfig, LocalAsrError};
pub use probe::{AsrProbe, ProbeModels};
pub use transcriber::{
    LocalWhisperTranscriber, RemoteAsrTranscriber, TranscribeError, Transcriber, from_clients,
};

use serde::{Deserialize, Serialize};

use crate::db::models::Word;

/// Result of an ASR request. Persistence and speaker handling belong to the
/// caller; the adapter only talks to an OpenAI-compatible endpoint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transcription {
    pub text: String,
    pub language: Option<String>,
    pub duration_ms: Option<i64>,
    pub words: Vec<Word>,
    pub segments: Vec<AsrSegment>,
    pub provider: String,
    pub model: String,
    pub word_timestamps: bool,
}

/// A timed segment returned by the provider. Used as a fallback when word
/// timestamps are unavailable; segment text is never split into fake words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsrSegment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

pub(crate) struct ParsedTranscription {
    pub text: String,
    pub language: Option<String>,
    pub duration_ms: Option<i64>,
    pub words: Vec<Word>,
    pub segments: Vec<AsrSegment>,
    pub word_timestamps: bool,
}
