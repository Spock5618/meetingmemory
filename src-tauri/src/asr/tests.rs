use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use super::*;

#[derive(Debug, Clone)]
struct RecordedRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl RecordedRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }

    fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

struct MockResponse {
    status: u16,
    body: String,
}

impl MockResponse {
    fn json(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            body: body.into(),
        }
    }
}

struct MockServer {
    base_url: String,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
}

fn spawn_mock(responses: Vec<MockResponse>) -> MockServer {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let address = listener.local_addr().expect("mock address");
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&requests);

    thread::spawn(move || {
        for response in responses {
            let (mut stream, _) = listener.accept().expect("accept request");
            let request = read_request(&mut stream);
            captured.lock().expect("requests lock").push(request);
            write_response(&mut stream, response.status, &response.body);
        }

        // Fail extra requests fast instead of letting a test hang until the
        // client timeout.
        for _ in 0..2 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let _ = read_request(&mut stream);
            write_response(&mut stream, 500, r#"{"error":"unexpected request"}"#);
        }
    });

    MockServer {
        base_url: format!("http://{address}/v1"),
        requests,
    }
}

fn read_request(stream: &mut TcpStream) -> RecordedRequest {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("read timeout");
    let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));

    let mut request_line = String::new();
    reader.read_line(&mut request_line).expect("request line");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();

    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).expect("header line");
        if line == "\r\n" || line == "\n" || line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }

    let length = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0_u8; length];
    reader.read_exact(&mut body).expect("request body");

    RecordedRequest {
        method,
        path,
        headers,
        body,
    }
}

fn write_response(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).expect("response head");
    stream.write_all(body.as_bytes()).expect("response body");
    stream.flush().expect("flush response");
}

fn synthetic_wav(directory: &Path) -> PathBuf {
    let path = directory.join("audio.wav");
    // The mock endpoint does not parse the payload; this is a placeholder,
    // not a real recording.
    fs::write(&path, b"RIFF\x00\x00\x00\x00WAVEfmt ").expect("synthetic wav");
    path
}

fn client(config: AsrConfig) -> AsrClient {
    AsrClient::new(config).expect("client")
}

fn base_config(server: &MockServer) -> AsrConfig {
    AsrConfig::new(&server.base_url, "whisper-test").expect("config")
}

#[tokio::test]
async fn sends_openai_compatible_request_and_parses_words() {
    let response = r#"{
        "task": "transcribe",
        "language": "ru",
        "duration": 2.5,
        "text": "Person A, test meeting.",
        "words": [
            {"word": "Person", "start": 0.0, "end": 0.4, "probability": 0.91},
            {"word": "A", "start": 0.5, "end": 0.7, "probability": 0.93}
        ],
        "segments": [
            {"id": 0, "start": 0.0, "end": 2.5, "text": "Person A, test meeting."}
        ]
    }"#;
    let server = spawn_mock(vec![MockResponse::json(200, response)]);
    let directory = tempfile::tempdir().expect("tempdir");
    let wav = synthetic_wav(directory.path());

    let mut config = base_config(&server);
    config.api_key = Some("test-key".to_string());
    config.language = Some("ru".to_string());

    let transcription = client(config)
        .transcribe(&wav, None)
        .await
        .expect("transcribe");

    assert_eq!(transcription.text, "Person A, test meeting.");
    assert_eq!(transcription.language.as_deref(), Some("ru"));
    assert_eq!(transcription.duration_ms, Some(2_500));
    assert_eq!(transcription.provider, "openai-compatible");
    assert_eq!(transcription.model, "whisper-test");
    assert!(transcription.word_timestamps);
    assert_eq!(transcription.words.len(), 2);
    assert_eq!(transcription.words[0].text, "Person");
    assert_eq!(transcription.words[0].end_ms, 400);
    assert_eq!(transcription.words[0].confidence, Some(0.91));
    assert_eq!(transcription.segments.len(), 1);

    let requests = server.requests.lock().expect("requests lock");
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, "/v1/audio/transcriptions");
    assert!(
        request
            .header("content-type")
            .is_some_and(|value| value.starts_with("multipart/form-data; boundary="))
    );
    assert_eq!(request.header("authorization"), Some("Bearer test-key"));

    let body = request.body_text();
    let body_lower = body.to_ascii_lowercase();
    assert!(body.contains("name=\"model\""));
    assert!(body.contains("whisper-test"));
    assert!(body.contains("name=\"response_format\""));
    assert!(body.contains("verbose_json"));
    assert!(body.contains("name=\"timestamp_granularities[]\""));
    assert!(body.contains("name=\"language\""));
    assert!(body.contains("name=\"file\"; filename=\"audio.wav\""));
    assert!(body_lower.contains("content-type: audio/wav"));
}

#[tokio::test]
async fn falls_back_to_segments_and_omits_auto_language() {
    let response = r#"{
        "duration": 3.4,
        "segments": [
            {"start": 0.0, "end": 1.2, "text": "Hello"},
            {"start": 1.2, "end": 3.4, "text": "world"}
        ]
    }"#;
    let server = spawn_mock(vec![MockResponse::json(200, response)]);
    let directory = tempfile::tempdir().expect("tempdir");
    let wav = synthetic_wav(directory.path());

    let mut config = base_config(&server);
    config.language = Some("auto".to_string());

    let transcription = client(config)
        .transcribe(&wav, None)
        .await
        .expect("transcribe");

    assert_eq!(transcription.text, "Hello world");
    assert!(!transcription.word_timestamps);
    assert!(transcription.words.is_empty());
    assert_eq!(transcription.segments.len(), 2);

    let requests = server.requests.lock().expect("requests lock");
    assert!(!requests[0].body_text().contains("name=\"language\""));
}

#[tokio::test]
async fn retries_once_without_word_timestamp_parameter() {
    let server = spawn_mock(vec![
        MockResponse::json(400, r#"{"error":"unknown field timestamp_granularities"}"#),
        MockResponse::json(200, r#"{"text":"Person A"}"#),
    ]);
    let directory = tempfile::tempdir().expect("tempdir");
    let wav = synthetic_wav(directory.path());

    let transcription = client(base_config(&server))
        .transcribe(&wav, None)
        .await
        .expect("transcribe");

    assert_eq!(transcription.text, "Person A");
    let requests = server.requests.lock().expect("requests lock");
    assert_eq!(requests.len(), 2);
    assert!(
        requests[0]
            .body_text()
            .contains("name=\"timestamp_granularities[]\"")
    );
    assert!(
        !requests[1]
            .body_text()
            .contains("name=\"timestamp_granularities[]\"")
    );
}

#[tokio::test]
async fn provider_errors_do_not_leak_the_key() {
    let long_body = format!(r#"{{"error":"invalid key test-key: {}"}}"#, "x".repeat(500));
    let server = spawn_mock(vec![MockResponse::json(401, long_body)]);
    let directory = tempfile::tempdir().expect("tempdir");
    let wav = synthetic_wav(directory.path());

    let mut config = base_config(&server);
    config.api_key = Some("test-key".to_string());

    let error = client(config)
        .transcribe(&wav, None)
        .await
        .expect_err("must fail");
    let message = error.to_string();
    assert!(matches!(error, AsrError::Status { status: 401, .. }));
    assert!(!message.contains("test-key"));
    assert!(message.contains("<redacted>"));
    assert!(message.len() < 400);
    assert_eq!(server.requests.lock().expect("requests lock").len(), 1);
}

#[tokio::test]
async fn invalid_json_is_rejected() {
    let server = spawn_mock(vec![MockResponse::json(200, "not json")]);
    let directory = tempfile::tempdir().expect("tempdir");
    let wav = synthetic_wav(directory.path());

    assert!(matches!(
        client(base_config(&server)).transcribe(&wav, None).await,
        Err(AsrError::InvalidResponse(_))
    ));
}

#[tokio::test]
async fn oversized_response_is_rejected() {
    let server = spawn_mock(vec![MockResponse::json(
        200,
        r#"{"text":"Person A, test meeting."}"#,
    )]);
    let directory = tempfile::tempdir().expect("tempdir");
    let wav = synthetic_wav(directory.path());

    let mut config = base_config(&server);
    config.max_response_bytes = 8;

    assert!(matches!(
        client(config).transcribe(&wav, None).await,
        Err(AsrError::ResponseTooLarge { .. })
    ));
}

#[tokio::test]
async fn probe_lists_models_without_audio_or_transcription() {
    let server = spawn_mock(vec![MockResponse::json(
        200,
        r#"{"data":[{"id":"whisper-1"},{"id":"large-v3"}]}"#,
    )]);
    let probe = AsrProbe::new(&server.base_url, Some("test-key")).expect("probe");

    let models = probe.list_models().await.expect("models");
    assert_eq!(models, vec!["large-v3", "whisper-1"]);

    let requests = server.requests.lock().expect("requests lock");
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.method, "GET");
    assert_eq!(request.path, "/v1/models");
    assert_eq!(request.header("authorization"), Some("Bearer test-key"));
    assert!(request.body.is_empty());
    assert!(
        request
            .header("content-type")
            .is_none_or(|value| !value.starts_with("multipart/form-data"))
    );
}

#[tokio::test]
async fn probe_maps_unauthorized_and_unsupported_statuses() {
    let unauthorized = spawn_mock(vec![MockResponse::json(401, r#"{"error":"invalid key"}"#)]);
    let error = AsrProbe::new(&unauthorized.base_url, Some("test-key"))
        .expect("probe")
        .list_models()
        .await
        .expect_err("401");
    assert!(matches!(error, AsrError::ProbeUnauthorized));

    let unsupported = spawn_mock(vec![MockResponse::json(404, r#"{"error":"not found"}"#)]);
    let error = AsrProbe::new(&unsupported.base_url, None)
        .expect("probe")
        .list_models()
        .await
        .expect_err("404");
    assert!(matches!(error, AsrError::ProbeUnsupported));

    let invalid = spawn_mock(vec![MockResponse::json(200, "not json")]);
    let error = AsrProbe::new(&invalid.base_url, None)
        .expect("probe")
        .list_models()
        .await
        .expect_err("invalid json");
    assert!(matches!(error, AsrError::ProbeUnsupported));
}

#[tokio::test]
async fn local_file_errors_are_typed() {
    let directory = tempfile::tempdir().expect("tempdir");
    let server = spawn_mock(Vec::new());
    let asr = client(base_config(&server));

    assert!(matches!(
        asr.transcribe(&directory.path().join("missing.wav"), None)
            .await,
        Err(AsrError::FileNotFound)
    ));
    assert!(matches!(
        asr.transcribe(directory.path(), None).await,
        Err(AsrError::FileNotFile)
    ));

    let empty = directory.path().join("empty.wav");
    fs::write(&empty, b"").expect("empty file");
    assert!(matches!(
        asr.transcribe(&empty, None).await,
        Err(AsrError::FileEmpty)
    ));

    let wav = synthetic_wav(directory.path());
    let mut config = base_config(&server);
    config.max_upload_bytes = 4;
    assert!(matches!(
        client(config).transcribe(&wav, None).await,
        Err(AsrError::FileTooLarge { .. })
    ));
}
