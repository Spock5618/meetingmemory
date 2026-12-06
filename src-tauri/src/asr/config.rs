use std::fmt;
use std::net::IpAddr;
use std::time::Duration;

use reqwest::Url;

use super::error::{AsrError, AsrResult};

pub const ENV_URL: &str = "MEETINGMEMORY_ASR_URL";
pub const ENV_MODEL: &str = "MEETINGMEMORY_ASR_MODEL";
pub const ENV_LANGUAGE: &str = "MEETINGMEMORY_ASR_LANGUAGE";
pub const ENV_API_KEY: &str = "MEETINGMEMORY_ASR_API_KEY";
pub const ENV_PROVIDER: &str = "MEETINGMEMORY_ASR_PROVIDER";

pub const DEFAULT_PROVIDER: &str = "openai-compatible";

const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const DEFAULT_MAX_UPLOAD_BYTES: u64 = 512 * 1024 * 1024;
const DEFAULT_MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;

/// Configuration for an OpenAI-compatible transcription endpoint.
///
/// The API key is held in memory only and never logged, persisted, or
/// included in error messages. `Debug` redacts it.
#[derive(Clone)]
pub struct AsrConfig {
    /// Base URL, for example `http://127.0.0.1:8000/v1`.
    /// A full `.../audio/transcriptions` URL is also accepted.
    pub base_url: Url,
    pub model: String,
    pub provider: String,
    pub language: Option<String>,
    pub api_key: Option<String>,
    pub connect_timeout: Duration,
    pub request_timeout: Duration,
    pub max_upload_bytes: u64,
    pub max_response_bytes: usize,
}

impl AsrConfig {
    pub fn new(base_url: &str, model: &str) -> AsrResult<Self> {
        let config = Self {
            base_url: parse_base_url(base_url)?,
            model: model.trim().to_string(),
            provider: DEFAULT_PROVIDER.to_string(),
            language: None,
            api_key: None,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            max_upload_bytes: DEFAULT_MAX_UPLOAD_BYTES,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
        };
        config.validate()?;
        Ok(config)
    }

    /// Build a configuration from environment variables.
    ///
    /// Returns `Ok(None)` when [`ENV_URL`] is not set: the application starts
    /// without an ASR client and never contacts an endpoint implicitly.
    pub fn from_env() -> AsrResult<Option<Self>> {
        let Some(base_url) = env_value(ENV_URL) else {
            return Ok(None);
        };
        let model = env_value(ENV_MODEL).ok_or_else(|| {
            AsrError::invalid_config(format!("{ENV_URL} is set but {ENV_MODEL} is missing"))
        })?;
        let mut config = Self::new(&base_url, &model)?;
        config.language = env_value(ENV_LANGUAGE)
            .as_deref()
            .and_then(normalize_language);
        config.api_key = env_value(ENV_API_KEY);
        if let Some(provider) = env_value(ENV_PROVIDER) {
            config.provider = provider;
        }
        config.validate()?;
        Ok(Some(config))
    }

    pub fn validate(&self) -> AsrResult<()> {
        if self.model.trim().is_empty() {
            return Err(AsrError::invalid_config("model must not be empty"));
        }
        if self.provider.trim().is_empty() {
            return Err(AsrError::invalid_config("provider must not be empty"));
        }
        if self.connect_timeout.is_zero() || self.request_timeout.is_zero() {
            return Err(AsrError::invalid_config(
                "timeouts must be greater than zero",
            ));
        }
        if self.max_upload_bytes == 0 {
            return Err(AsrError::invalid_config(
                "max_upload_bytes must be greater than zero",
            ));
        }
        if self.max_response_bytes == 0 {
            return Err(AsrError::invalid_config(
                "max_response_bytes must be greater than zero",
            ));
        }
        validate_endpoint_url(&self.base_url)?;
        Ok(())
    }

    /// The effective transcription URL.
    pub(crate) fn endpoint(&self) -> Url {
        let mut url = self.base_url.clone();
        let path = url.path().trim_end_matches('/');
        let path = if path.ends_with("/audio/transcriptions") {
            path.to_string()
        } else if path.is_empty() {
            "/audio/transcriptions".to_string()
        } else {
            format!("{path}/audio/transcriptions")
        };
        url.set_path(&path);
        url
    }

    /// Language for the request, ignoring empty values and `auto`.
    pub(crate) fn request_language(&self, override_language: Option<&str>) -> Option<String> {
        override_language
            .and_then(normalize_language)
            .or_else(|| self.language.as_deref().and_then(normalize_language))
    }
}

impl fmt::Debug for AsrConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AsrConfig")
            .field("base_url", &self.base_url.as_str())
            .field("model", &self.model)
            .field("provider", &self.provider)
            .field("language", &self.language)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("connect_timeout", &self.connect_timeout)
            .field("request_timeout", &self.request_timeout)
            .field("max_upload_bytes", &self.max_upload_bytes)
            .field("max_response_bytes", &self.max_response_bytes)
            .finish()
    }
}

pub(crate) fn parse_base_url(raw: &str) -> AsrResult<Url> {
    let url = Url::parse(raw.trim())
        .map_err(|_| AsrError::invalid_config("base URL is not a valid URL"))?;
    validate_endpoint_url(&url)?;
    Ok(url)
}

pub(crate) fn validate_endpoint_url(url: &Url) -> AsrResult<()> {
    match url.scheme() {
        "https" => {}
        "http" if is_loopback(url) => {}
        "http" => return Err(AsrError::InsecureScheme),
        _ => {
            return Err(AsrError::invalid_config("base URL must use http or https"));
        }
    }
    if url.host_str().is_none() {
        return Err(AsrError::invalid_config("base URL must include a host"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AsrError::invalid_config(
            "base URL must not contain credentials",
        ));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(AsrError::invalid_config(
            "base URL must not contain a query or fragment",
        ));
    }
    Ok(())
}

/// Whether `raw` parses as a URL whose host is loopback.
///
/// Used by the settings layer to distinguish local and remote endpoints
/// without exposing URL parsing rules to the WebView.
pub fn is_loopback_url(raw: &str) -> bool {
    Url::parse(raw.trim())
        .map(|url| is_loopback(&url))
        .unwrap_or(false)
}

pub(crate) fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.parse::<IpAddr>()
        .map(|address| address.is_loopback())
        .unwrap_or(false)
}

fn env_value(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn normalize_language(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.eq_ignore_ascii_case("auto") {
        None
    } else {
        Some(value.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_https_and_loopback_http() {
        assert!(AsrConfig::new("https://asr.example.test/v1", "whisper-1").is_ok());
        assert!(AsrConfig::new("http://127.0.0.1:8000/v1", "whisper-1").is_ok());
        assert!(AsrConfig::new("http://localhost:8000/v1", "whisper-1").is_ok());
        assert!(AsrConfig::new("http://[::1]:8000/v1", "whisper-1").is_ok());
    }

    #[test]
    fn rejects_insecure_or_malformed_urls() {
        assert!(matches!(
            AsrConfig::new("http://asr.example.test/v1", "whisper-1"),
            Err(AsrError::InsecureScheme)
        ));
        assert!(AsrConfig::new("ftp://127.0.0.1/v1", "whisper-1").is_err());
        assert!(AsrConfig::new("not a url", "whisper-1").is_err());
        assert!(AsrConfig::new("http://user:pass@127.0.0.1:8000/v1", "whisper-1").is_err());
        assert!(AsrConfig::new("http://127.0.0.1:8000/v1?key=value", "whisper-1").is_err());
        assert!(AsrConfig::new("http://127.0.0.1:8000/v1", "  ").is_err());
    }

    #[test]
    fn builds_endpoint_from_base_or_full_url() {
        let base = AsrConfig::new("http://127.0.0.1:8000/v1", "whisper-1").expect("config");
        assert_eq!(
            base.endpoint().as_str(),
            "http://127.0.0.1:8000/v1/audio/transcriptions"
        );

        let slash = AsrConfig::new("http://127.0.0.1:8000/v1/", "whisper-1").expect("config");
        assert_eq!(
            slash.endpoint().as_str(),
            "http://127.0.0.1:8000/v1/audio/transcriptions"
        );

        let host_only = AsrConfig::new("http://127.0.0.1:8000", "whisper-1").expect("config");
        assert_eq!(
            host_only.endpoint().as_str(),
            "http://127.0.0.1:8000/audio/transcriptions"
        );

        let full = AsrConfig::new("http://127.0.0.1:8000/v1/audio/transcriptions", "whisper-1")
            .expect("config");
        assert_eq!(
            full.endpoint().as_str(),
            "http://127.0.0.1:8000/v1/audio/transcriptions"
        );
    }

    #[test]
    fn debug_redacts_api_key() {
        let mut config = AsrConfig::new("http://127.0.0.1:8000/v1", "whisper-1").expect("config");
        config.api_key = Some("super-secret-key".to_string());
        let debug = format!("{config:?}");
        assert!(!debug.contains("super-secret-key"));
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn auto_language_is_ignored() {
        let mut config = AsrConfig::new("http://127.0.0.1:8000/v1", "whisper-1").expect("config");
        assert_eq!(config.request_language(Some("auto")), None);
        assert_eq!(config.request_language(Some(" ")), None);
        assert_eq!(config.request_language(Some("ru")), Some("ru".to_string()));
        config.language = Some("en".to_string());
        assert_eq!(config.request_language(None), Some("en".to_string()));
    }
}
