use std::fs;
use std::path::Path;

use reqwest::Url;
use reqwest::multipart;

use super::Transcription;
use super::config::AsrConfig;
use super::error::{AsrError, AsrResult};
use super::wire;

const STATUS_BODY_LIMIT: usize = 4 * 1024;
const MESSAGE_LIMIT: usize = 300;

/// Client for an OpenAI-compatible `POST /audio/transcriptions` endpoint.
#[derive(Debug, Clone)]
pub struct AsrClient {
    http: reqwest::Client,
    config: AsrConfig,
}

impl AsrClient {
    pub fn new(config: AsrConfig) -> AsrResult<Self> {
        config.validate()?;
        install_crypto_provider();
        let http = reqwest::Client::builder()
            .connect_timeout(config.connect_timeout)
            .timeout(config.request_timeout)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("MeetingMemory/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| AsrError::invalid_config("failed to build the HTTP client"))?;
        Ok(Self { http, config })
    }

    pub fn config(&self) -> &AsrConfig {
        &self.config
    }

    /// Transcribe a normalized mono 16 kHz WAV file.
    ///
    /// The caller owns persistence: this method does not write to SQLite and
    /// does not interpret speaker labels from the provider.
    pub async fn transcribe(&self, wav: &Path, language: Option<&str>) -> AsrResult<Transcription> {
        let metadata = fs::metadata(wav).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                AsrError::FileNotFound
            } else {
                AsrError::Io(error)
            }
        })?;
        if !metadata.is_file() {
            return Err(AsrError::FileNotFile);
        }
        if metadata.len() == 0 {
            return Err(AsrError::FileEmpty);
        }
        if metadata.len() > self.config.max_upload_bytes {
            return Err(AsrError::FileTooLarge {
                size: metadata.len(),
                max: self.config.max_upload_bytes,
            });
        }

        let endpoint = self.config.endpoint();
        let language = self.config.request_language(language);
        let bytes = match self.post(&endpoint, wav, language.as_deref(), true).await {
            Err(AsrError::Status { status, message })
                if is_timestamp_parameter_error(status, &message) =>
            {
                self.post(&endpoint, wav, language.as_deref(), false)
                    .await?
            }
            other => other?,
        };

        let parsed = wire::parse(&bytes)?;
        Ok(Transcription {
            text: parsed.text,
            language: parsed.language,
            duration_ms: parsed.duration_ms,
            words: parsed.words,
            segments: parsed.segments,
            provider: self.config.provider.clone(),
            model: self.config.model.clone(),
            word_timestamps: parsed.word_timestamps,
        })
    }

    async fn post(
        &self,
        endpoint: &Url,
        wav: &Path,
        language: Option<&str>,
        include_word_timestamps: bool,
    ) -> AsrResult<Vec<u8>> {
        let response = self
            .send(endpoint, wav, language, include_word_timestamps)
            .await?;
        let status = response.status();
        if !status.is_success() {
            let body = read_status_body(response).await;
            return Err(AsrError::Status {
                status: status.as_u16(),
                message: sanitize_message(
                    &body,
                    &[
                        endpoint.as_str(),
                        self.config.base_url.as_str(),
                        self.config.api_key.as_deref().unwrap_or_default(),
                    ],
                ),
            });
        }
        read_limited(response, self.config.max_response_bytes).await
    }

    async fn send(
        &self,
        endpoint: &Url,
        wav: &Path,
        language: Option<&str>,
        include_word_timestamps: bool,
    ) -> AsrResult<reqwest::Response> {
        let mut form = multipart::Form::new()
            .text("model", self.config.model.clone())
            .text("response_format", "verbose_json");
        if include_word_timestamps {
            form = form.text("timestamp_granularities[]", "word");
        }
        if let Some(language) = language {
            form = form.text("language", language.to_string());
        }

        let part = multipart::Part::file(wav).await?;
        let part = part
            .file_name("audio.wav")
            .mime_str("audio/wav")
            .map_err(|_| AsrError::invalid_config("invalid multipart content type"))?;
        form = form.part("file", part);

        let mut request = self.http.post(endpoint.clone()).multipart(form);
        if let Some(api_key) = &self.config.api_key {
            request = request.bearer_auth(api_key);
        }
        request.send().await.map_err(map_reqwest_error)
    }
}

/// reqwest is built with `rustls-no-provider`; install the ring provider
/// once. An already-installed provider is left untouched. The deprecated
/// constructor is used because the aws-lc-rs alternative pulls a heavy C
/// build into all three desktop targets.
#[allow(deprecated)]
pub(crate) fn install_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

async fn read_limited(mut response: reqwest::Response, limit: usize) -> AsrResult<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(map_reqwest_error)? {
        if body.len().saturating_add(chunk.len()) > limit {
            return Err(AsrError::ResponseTooLarge { max: limit });
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn read_status_body(mut response: reqwest::Response) -> Vec<u8> {
    let mut body = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        if body.len().saturating_add(chunk.len()) > STATUS_BODY_LIMIT {
            break;
        }
        body.extend_from_slice(&chunk);
    }
    body
}

pub(crate) fn map_reqwest_error(error: reqwest::Error) -> AsrError {
    if error.is_timeout() {
        AsrError::Timeout
    } else if error.is_connect() {
        AsrError::Http("could not connect to the ASR endpoint".to_string())
    } else if error.is_body() || error.is_decode() {
        AsrError::InvalidResponse("could not read the response body".to_string())
    } else {
        AsrError::Http("request failed".to_string())
    }
}

fn is_timestamp_parameter_error(status: u16, message: &str) -> bool {
    if !matches!(status, 400 | 422) {
        return false;
    }
    let message = message.to_ascii_lowercase();
    [
        "timestamp",
        "granularit",
        "unknown field",
        "unexpected field",
        "extra field",
        "unrecognized",
    ]
    .iter()
    .any(|needle| message.contains(needle))
}

/// Remove endpoint URLs and the API key from provider diagnostics, strip
/// control characters, and cap the length.
pub(crate) fn sanitize_message(raw: &[u8], sensitive: &[&str]) -> String {
    let mut text = String::from_utf8_lossy(raw).into_owned();
    for value in sensitive {
        if !value.is_empty() {
            text = text.replace(value, "<redacted>");
        }
    }
    let text: String = text
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed: String = collapsed.chars().take(MESSAGE_LIMIT).collect();
    if trimmed.is_empty() {
        "no diagnostic body".to_string()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizer_removes_sensitive_values_and_controls() {
        let raw = b"error at http://127.0.0.1:8000/v1/audio/transcriptions\nkey=test-key\x07";
        let message = sanitize_message(
            raw,
            &["http://127.0.0.1:8000/v1/audio/transcriptions", "test-key"],
        );
        assert!(!message.contains("127.0.0.1"));
        assert!(!message.contains("test-key"));
        assert!(message.contains("<redacted>"));
        assert!(!message.contains('\n'));
    }

    #[test]
    fn empty_message_has_fallback() {
        assert_eq!(sanitize_message(b" \n\t", &[]), "no diagnostic body");
    }

    #[test]
    fn retry_only_for_timestamp_parameter_errors() {
        assert!(is_timestamp_parameter_error(
            400,
            "unknown field timestamp_granularities"
        ));
        assert!(is_timestamp_parameter_error(422, "unexpected field"));
        assert!(!is_timestamp_parameter_error(400, "invalid api key"));
        assert!(!is_timestamp_parameter_error(
            500,
            "unknown field timestamp_granularities"
        ));
    }
}
