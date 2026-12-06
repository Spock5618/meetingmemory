//! Metadata-only discovery of ASR models through an OpenAI-compatible
//! `GET {base}/models` endpoint.
//!
//! A probe never uploads audio, never creates a job and never touches SQLite or
//! the keychain. It only asks the server which model identifiers it advertises.

use std::fmt;
use std::time::Duration;

use reqwest::Url;
use serde_json::Value;

use super::client::{install_crypto_provider, map_reqwest_error};
use super::config::parse_base_url;
use super::error::{AsrError, AsrResult};

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const MAX_MODELS: usize = 200;
const MAX_MODEL_ID: usize = 128;

/// A safe snapshot of the model identifiers advertised by the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeModels {
    pub models: Vec<String>,
}

/// Client for the model-list probe.
///
/// The endpoint URL and API key are kept in memory only. `Debug` redacts both.
pub struct AsrProbe {
    http: reqwest::Client,
    base_url: Url,
    api_key: Option<String>,
}

impl AsrProbe {
    pub fn new(base_url: &str, api_key: Option<&str>) -> AsrResult<Self> {
        let base_url = parse_base_url(base_url)?;
        install_crypto_provider();
        let http = reqwest::Client::builder()
            .connect_timeout(PROBE_TIMEOUT)
            .timeout(PROBE_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("MeetingMemory/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| AsrError::invalid_config("failed to build the probe HTTP client"))?;
        let api_key = api_key
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        Ok(Self {
            http,
            base_url,
            api_key,
        })
    }

    /// Effective `.../models` URL.
    ///
    /// A trailing `/audio/transcriptions` suffix is removed before `/models`
    /// is appended, so both a base URL and a full transcription URL work.
    pub fn models_endpoint(&self) -> Url {
        let mut url = self.base_url.clone();
        let path = url.path().trim_end_matches('/').to_string();
        let path = path
            .strip_suffix("/audio/transcriptions")
            .map(str::to_string)
            .unwrap_or(path);
        let path = if path.is_empty() {
            "/models".to_string()
        } else {
            format!("{path}/models")
        };
        url.set_path(&path);
        url
    }

    /// Fetch and parse the model list. No audio is sent.
    pub async fn list_models(&self) -> AsrResult<Vec<String>> {
        let endpoint = self.models_endpoint();
        let mut request = self.http.get(endpoint);
        if let Some(api_key) = &self.api_key {
            request = request.bearer_auth(api_key);
        }
        let response = request.send().await.map_err(map_reqwest_error)?;
        let status = response.status();
        if !status.is_success() {
            return Err(status_error(status.as_u16()));
        }
        let body = read_limited(response, MAX_RESPONSE_BYTES).await?;
        parse_models(&body)
    }
}

impl fmt::Debug for AsrProbe {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AsrProbe")
            .field("base_url", &"<redacted>")
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .finish()
    }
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

/// Map an HTTP status to a stable probe error without copying the provider body.
fn status_error(status: u16) -> AsrError {
    match status {
        401 | 403 => AsrError::ProbeUnauthorized,
        404 | 405 => AsrError::ProbeUnsupported,
        _ => AsrError::Status {
            status,
            message: "model listing failed".to_string(),
        },
    }
}

/// Parse the supported model-list shapes:
///
/// - `{"data":[{"id":"whisper-1"}]}`
/// - `{"models":[{"id":"whisper-1"}]}`
/// - `["whisper-1"]` or `{"data":["whisper-1"]}`
///
/// Unknown shapes are rejected as `ProbeUnsupported` instead of silently
/// returning an empty success.
fn parse_models(body: &[u8]) -> AsrResult<Vec<String>> {
    let value: Value = serde_json::from_slice(body).map_err(|_| AsrError::ProbeUnsupported)?;
    let items = match &value {
        Value::Array(items) => items,
        Value::Object(map) => match map.get("data").or_else(|| map.get("models")) {
            Some(Value::Array(items)) => items,
            _ => return Err(AsrError::ProbeUnsupported),
        },
        _ => return Err(AsrError::ProbeUnsupported),
    };
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Value::String(id) => ids.push(id.clone()),
            Value::Object(map) => match map.get("id") {
                Some(Value::String(id)) => ids.push(id.clone()),
                _ => return Err(AsrError::ProbeUnsupported),
            },
            _ => return Err(AsrError::ProbeUnsupported),
        }
    }
    Ok(sanitize_ids(ids))
}

/// Normalize model identifiers for a stable UI: strip control characters,
/// trim, drop empty values, cap length, deduplicate, sort and limit.
fn sanitize_ids(ids: Vec<String>) -> Vec<String> {
    let mut result = Vec::new();
    for raw in ids {
        let cleaned: String = raw
            .chars()
            .filter(|character| !character.is_control())
            .collect();
        let cleaned = cleaned.trim();
        if cleaned.is_empty() {
            continue;
        }
        let cleaned: String = cleaned.chars().take(MAX_MODEL_ID).collect();
        if !result.contains(&cleaned) {
            result.push(cleaned);
        }
    }
    result.sort();
    result.truncate(MAX_MODELS);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(base: &str) -> AsrProbe {
        AsrProbe::new(base, None).expect("probe")
    }

    fn models(body: &str) -> AsrResult<Vec<String>> {
        parse_models(body.as_bytes())
    }

    #[test]
    fn builds_models_endpoint_from_base_and_full_urls() {
        assert_eq!(
            probe("http://127.0.0.1:8000/v1").models_endpoint().as_str(),
            "http://127.0.0.1:8000/v1/models"
        );
        assert_eq!(
            probe("http://127.0.0.1:8000/v1/")
                .models_endpoint()
                .as_str(),
            "http://127.0.0.1:8000/v1/models"
        );
        assert_eq!(
            probe("http://127.0.0.1:8000").models_endpoint().as_str(),
            "http://127.0.0.1:8000/models"
        );
        assert_eq!(
            probe("http://127.0.0.1:8000/v1/audio/transcriptions")
                .models_endpoint()
                .as_str(),
            "http://127.0.0.1:8000/v1/models"
        );
        assert_eq!(
            probe("http://127.0.0.1:8000/v1/audio/transcriptions/")
                .models_endpoint()
                .as_str(),
            "http://127.0.0.1:8000/v1/models"
        );
    }

    #[test]
    fn parses_supported_model_list_shapes() {
        assert_eq!(
            models(r#"{"data":[{"id":"whisper-1"}]}"#).expect("data objects"),
            vec!["whisper-1"]
        );
        assert_eq!(
            models(r#"{"models":[{"id":"whisper-1"}]}"#).expect("models objects"),
            vec!["whisper-1"]
        );
        assert_eq!(
            models(r#"["whisper-1"]"#).expect("string array"),
            vec!["whisper-1"]
        );
        assert_eq!(
            models(r#"{"data":["whisper-1"]}"#).expect("data strings"),
            vec!["whisper-1"]
        );
        assert_eq!(
            models(r#"{"data":[]}"#).expect("empty"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn rejects_unknown_shapes() {
        for body in [
            "not json",
            r#"{"foo":1}"#,
            r#"{"data":"whisper-1"}"#,
            r#"[{"name":"whisper-1"}]"#,
            r#"[1]"#,
            r#""whisper-1""#,
        ] {
            assert!(
                matches!(models(body), Err(AsrError::ProbeUnsupported)),
                "body accepted: {body}"
            );
        }
    }

    #[test]
    fn sanitizes_deduplicates_sorts_and_limits_ids() {
        let parsed = models(
            r#"{"data":[
                {"id":"  whisper-1  "},
                {"id":"whisper-1"},
                {"id":""},
                {"id":"aaa\u0007-control"},
                {"id":"zeta"}
            ]}"#,
        )
        .expect("models");
        assert_eq!(parsed, vec!["aaa-control", "whisper-1", "zeta"]);

        let long = format!(r#"["{}"]"#, "x".repeat(MAX_MODEL_ID + 40));
        let parsed = models(&long).expect("long id");
        assert_eq!(parsed[0].chars().count(), MAX_MODEL_ID);

        let many = format!(
            "{{\"data\":[{}]}}",
            (0..MAX_MODELS + 5)
                .map(|index| format!("{{\"id\":\"model-{index:03}\"}}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        assert_eq!(models(&many).expect("many models").len(), MAX_MODELS);
    }

    #[test]
    fn maps_statuses_to_stable_probe_errors() {
        assert!(matches!(status_error(401), AsrError::ProbeUnauthorized));
        assert!(matches!(status_error(403), AsrError::ProbeUnauthorized));
        assert!(matches!(status_error(404), AsrError::ProbeUnsupported));
        assert!(matches!(status_error(405), AsrError::ProbeUnsupported));
        assert!(matches!(
            status_error(500),
            AsrError::Status { status: 500, .. }
        ));
        assert!(matches!(
            status_error(503),
            AsrError::Status { status: 503, .. }
        ));
    }

    #[test]
    fn rejects_unsafe_urls() {
        assert!(matches!(
            AsrProbe::new("http://asr.example.test/v1", None),
            Err(AsrError::InsecureScheme)
        ));
        assert!(AsrProbe::new("ftp://127.0.0.1/v1", None).is_err());
        assert!(AsrProbe::new("not a url", None).is_err());
        assert!(AsrProbe::new("http://user:pass@127.0.0.1:8000/v1", None).is_err());
        assert!(AsrProbe::new("http://127.0.0.1:8000/v1?key=value", None).is_err());
        assert!(AsrProbe::new("http://127.0.0.1:8000/v1#fragment", None).is_err());
    }

    #[test]
    fn debug_redacts_endpoint_and_key() {
        let probe =
            AsrProbe::new("http://127.0.0.1:8000/v1", Some("super-secret-key")).expect("probe");
        let debug = format!("{probe:?}");
        assert!(!debug.contains("127.0.0.1"));
        assert!(!debug.contains("super-secret-key"));
        assert!(debug.contains("<redacted>"));
    }
}
