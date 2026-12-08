//! One sync interface for every Распознавание речи adapter.
//!
//! The pipeline and runtime know only [`Transcriber`]. The process boundary
//! (`meetingmemory-whisper`) and the OpenAI-compatible HTTP endpoint are
//! adapters behind the same seam, so adding a provider does not reach into
//! `queue/pipeline.rs` or `runtime.rs`.
//!
//! Errors stay split by adapter: [`TranscribeError::Local`] keeps the stable
//! `asr_*` codes used in `jobs.error`, while [`TranscribeError::Remote`] keeps
//! the existing HTTP diagnostics. No variant carries a path, URL, key or
//! transcript text.

use std::path::Path;
use std::sync::Arc;

use thiserror::Error;

use super::{AsrClient, AsrError, LocalAsrClient, LocalAsrError, Transcription};

/// Error returned across the ASR seam.
#[derive(Debug, Error)]
pub enum TranscribeError {
    #[error(transparent)]
    Remote(AsrError),
    #[error(transparent)]
    Local(LocalAsrError),
}

impl From<AsrError> for TranscribeError {
    fn from(error: AsrError) -> Self {
        Self::Remote(error)
    }
}

impl From<LocalAsrError> for TranscribeError {
    fn from(error: LocalAsrError) -> Self {
        Self::Local(error)
    }
}

impl TranscribeError {
    /// Stable code for the local engine; remote failures keep their existing
    /// UI mapping and intentionally have no `jobs.error` code here.
    pub const fn stable_code(&self) -> Option<&'static str> {
        match self {
            Self::Local(error) => Some(error.code()),
            Self::Remote(_) => None,
        }
    }
}

/// Everything a caller needs to turn one normalized WAV into a `Transcription`.
///
/// `cancel` is a no-op for the HTTP adapter; `is_local` lets runtime status
/// report local mode without knowing the concrete adapter.
pub trait Transcriber: Send + Sync {
    fn transcribe(
        &self,
        audio: &Path,
        language: Option<&str>,
    ) -> Result<Transcription, TranscribeError>;

    fn cancel(&self) {}

    fn is_local(&self) -> bool {
        false
    }
}

/// Adapter for the local `meetingmemory-whisper` process.
pub struct LocalWhisperTranscriber {
    client: LocalAsrClient,
}

impl LocalWhisperTranscriber {
    pub fn new(client: LocalAsrClient) -> Self {
        Self { client }
    }
}

impl Transcriber for LocalWhisperTranscriber {
    fn transcribe(
        &self,
        audio: &Path,
        language: Option<&str>,
    ) -> Result<Transcription, TranscribeError> {
        self.client
            .transcribe(audio, language)
            .map_err(TranscribeError::from)
    }

    fn cancel(&self) {
        self.client.cancel();
    }

    fn is_local(&self) -> bool {
        true
    }
}

/// Adapter for an OpenAI-compatible `POST /audio/transcriptions` endpoint.
pub struct RemoteAsrTranscriber {
    client: AsrClient,
}

impl RemoteAsrTranscriber {
    pub fn new(client: AsrClient) -> Self {
        Self { client }
    }
}

impl Transcriber for RemoteAsrTranscriber {
    fn transcribe(
        &self,
        audio: &Path,
        language: Option<&str>,
    ) -> Result<Transcription, TranscribeError> {
        let future = self.client.transcribe(audio, language);
        // Run the request on a scoped thread so a caller that happens to be
        // inside another async runtime does not hit a nested `block_on`.
        let result = std::thread::scope(|scope| {
            scope
                .spawn(|| tauri::async_runtime::block_on(future))
                .join()
                .map_err(|_| {
                    TranscribeError::Remote(AsrError::Http("ASR worker panicked".to_string()))
                })
        })??;
        Ok(result)
    }
}

/// Build the one adapter described by the settings layer.
///
/// The local adapter wins when both are supplied, matching the old pipeline
/// branch. Settings never return both, so this also keeps the failure case
/// deterministic.
pub fn from_clients(
    remote: Option<AsrClient>,
    local: Option<LocalAsrClient>,
) -> Option<Arc<dyn Transcriber>> {
    if let Some(client) = local {
        return Some(Arc::new(LocalWhisperTranscriber::new(client)));
    }
    remote.map(|client| Arc::new(RemoteAsrTranscriber::new(client)) as Arc<dyn Transcriber>)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_error_keeps_its_stable_code() {
        let error = TranscribeError::from(LocalAsrError::ModelMissing);
        assert_eq!(error.stable_code(), Some("asr_model_missing"));
        assert!(error.to_string().contains("local Whisper model"));
    }

    #[test]
    fn remote_error_has_no_job_code() {
        let error = TranscribeError::from(AsrError::Timeout);
        assert_eq!(error.stable_code(), None);
        assert!(error.to_string().contains("timed out"));
    }
}
