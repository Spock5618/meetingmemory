//! Local Whisper transcription through the pinned `whisper-cli` executable.
//!
//! The process is spawned without a shell, its JSON is read from stdout and the
//! transcript never touches a temporary file. Paths, URLs and SHA-256 digests
//! stay inside this module; callers receive typed errors and a
//! [`Transcription`](crate::asr::Transcription).

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;
use thiserror::Error;

use crate::asr::catalog::{self, LOCAL_PROVIDER};
use crate::asr::{AsrSegment, Transcription};
use crate::db::models::Word;

pub const ENV_WHISPER: &str = "MEETINGMEMORY_WHISPER";
pub const ENV_THREADS: &str = "MEETINGMEMORY_WHISPER_THREADS";

const MAX_JSON_BYTES: usize = 32 * 1024 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(25);
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const SILENCE_THRESHOLD: f32 = 0.01;

/// Stable local-ASR errors. No variant carries a path, URL or transcript.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum LocalAsrError {
    #[error("the local Whisper engine is missing")]
    EngineMissing,
    #[error("the local Whisper model is missing")]
    ModelMissing,
    #[error("the local Whisper model is corrupt")]
    ModelCorrupt,
    #[error("the audio file is missing")]
    AudioMissing,
    #[error("the audio file is not a valid mono 16 kHz WAV")]
    AudioInvalid,
    #[error("the local Whisper engine could not be started")]
    SpawnFailed,
    #[error("the local Whisper engine failed")]
    ProcessFailed,
    #[error("local transcription timed out")]
    Timeout,
    #[error("local transcription was cancelled")]
    Cancelled,
    #[error("the local Whisper engine returned invalid JSON")]
    InvalidOutput,
    #[error("the local Whisper engine returned too much output")]
    OutputTooLarge,
}

impl LocalAsrError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::EngineMissing => "asr_engine_missing",
            Self::ModelMissing => "asr_model_missing",
            Self::ModelCorrupt => "asr_model_corrupt",
            Self::AudioMissing | Self::AudioInvalid => "asr_audio_invalid",
            Self::SpawnFailed | Self::ProcessFailed => "asr_engine_failed",
            Self::Timeout => "asr_timeout",
            Self::Cancelled => "asr_cancelled",
            Self::InvalidOutput | Self::OutputTooLarge => "asr_engine_failed",
        }
    }
}

fn regular_nonempty(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_file() && metadata.len() > 0)
        .unwrap_or(false)
}

fn engine_names() -> [&'static OsStr; 2] {
    [
        OsStr::new("meetingmemory-whisper"),
        OsStr::new("whisper-cli"),
    ]
}

/// Resolve the bundled executable next to the application or in `PATH`.
///
/// The explicit environment variable is never overridden.
pub fn resolve_engine(explicit: Option<&str>) -> Option<PathBuf> {
    if let Some(value) = explicit.map(str::trim).filter(|value| !value.is_empty()) {
        let path = PathBuf::from(value);
        return regular_nonempty(&path).then_some(path);
    }

    if let Ok(current) = std::env::current_exe()
        && let Some(directory) = current.parent()
    {
        for name in engine_names() {
            let candidate = directory.join(name);
            if regular_nonempty(&candidate) {
                return Some(candidate);
            }
            let with_exe = directory.join(format!("{}.exe", name.to_string_lossy()));
            if regular_nonempty(&with_exe) {
                return Some(with_exe);
            }
        }
    }

    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        for name in engine_names() {
            let candidate = directory.join(name);
            if regular_nonempty(&candidate) {
                return Some(candidate);
            }
            let with_exe = directory.join(format!("{}.exe", name.to_string_lossy()));
            if regular_nonempty(&with_exe) {
                return Some(with_exe);
            }
        }
    }
    None
}

pub fn engine_available(explicit: Option<&str>) -> bool {
    resolve_engine(explicit).is_some()
}

/// Immutable configuration for one transcription process.
#[derive(Clone)]
pub struct LocalAsrConfig {
    pub engine: PathBuf,
    pub model: PathBuf,
    pub model_id: String,
    pub threads: u32,
    pub timeout: Duration,
}

fn configured_threads(explicit: Option<&str>) -> u32 {
    explicit
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|value| (1..=64).contains(value))
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|value| value.get() as u32)
                .unwrap_or(4)
                .clamp(1, 8)
        })
}

impl std::fmt::Debug for LocalAsrConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LocalAsrConfig")
            .field("model_id", &self.model_id)
            .field("threads", &self.threads)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl LocalAsrConfig {
    /// Build a configuration for an installed catalog model.
    pub fn from_model(
        model_id: &str,
        app_data: &Path,
        whisper_override: Option<&str>,
        threads_override: Option<&str>,
    ) -> Result<Self, LocalAsrError> {
        let definition = catalog::find(model_id).ok_or(LocalAsrError::ModelMissing)?;
        let (state, path) = catalog::verified_path(app_data, definition);
        let model = match state {
            catalog::ModelState::Installed => path.ok_or(LocalAsrError::ModelMissing)?,
            catalog::ModelState::Missing => return Err(LocalAsrError::ModelMissing),
            catalog::ModelState::Corrupt => return Err(LocalAsrError::ModelCorrupt),
        };
        let engine = resolve_engine(whisper_override).ok_or(LocalAsrError::EngineMissing)?;
        Ok(Self {
            engine,
            model,
            model_id: definition.id.clone(),
            threads: configured_threads(threads_override),
            timeout: DEFAULT_TIMEOUT,
        })
    }
}

/// The process boundary is injectable so tests never need the real binary.
pub trait WhisperRunner: Send + Sync {
    fn run(
        &self,
        config: &LocalAsrConfig,
        audio: &Path,
        language: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<String, LocalAsrError>;

    fn cancel(&self);
}

#[derive(Default)]
pub struct ProcessRunner {
    pid: Mutex<Option<u32>>,
}

impl ProcessRunner {
    fn kill(&self, child: &mut Child) {
        #[cfg(unix)]
        {
            if let Some(pid) = *self.pid.lock().unwrap_or_else(|error| error.into_inner())
                && let Ok(pid) = i32::try_from(pid)
            {
                // The child is started in its own process group; kill the group
                // so any helper thread process cannot outlive cancellation.
                unsafe {
                    libc::kill(-pid, libc::SIGKILL);
                }
            }
        }
        // On Unix the process group was killed above. On Windows only the
        // direct child is killed; whisper-cli has no child processes.
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl WhisperRunner for ProcessRunner {
    fn run(
        &self,
        config: &LocalAsrConfig,
        audio: &Path,
        language: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<String, LocalAsrError> {
        let mut command = Command::new(&config.engine);
        command
            .arg("-m")
            .arg(&config.model)
            .arg("-f")
            .arg(audio)
            .arg("-l")
            .arg(language.unwrap_or("auto"))
            .arg("-t")
            .arg(config.threads.to_string())
            .arg("-ojf")
            .arg("-of")
            .arg("-")
            .arg("-np")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }

        let mut child = command.spawn().map_err(|_| LocalAsrError::SpawnFailed)?;
        *self.pid.lock().unwrap_or_else(|error| error.into_inner()) = Some(child.id());

        let stdout = child.stdout.take().ok_or(LocalAsrError::SpawnFailed)?;
        let stderr = child.stderr.take().ok_or(LocalAsrError::SpawnFailed)?;
        let stdout_reader = std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let mut limited = stdout.take((MAX_JSON_BYTES + 1) as u64);
            let _ = limited.read_to_end(&mut buffer);
            buffer
        });
        // Drain stderr so the child cannot block on a full pipe. The content
        // is intentionally not retained or logged.
        let stderr_reader = std::thread::spawn(move || {
            let mut stderr = stderr;
            let mut sink = std::io::sink();
            let _ = std::io::copy(&mut stderr, &mut sink);
        });

        let started = Instant::now();
        let result = loop {
            if cancel.load(Ordering::SeqCst) {
                self.kill(&mut child);
                break Err(LocalAsrError::Cancelled);
            }
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break Ok(()),
                Ok(Some(_)) => break Err(LocalAsrError::ProcessFailed),
                Ok(None) => {
                    if started.elapsed() > config.timeout {
                        self.kill(&mut child);
                        break Err(LocalAsrError::Timeout);
                    }
                    std::thread::sleep(POLL_INTERVAL);
                }
                Err(_) => {
                    self.kill(&mut child);
                    break Err(LocalAsrError::ProcessFailed);
                }
            }
        };

        let output = stdout_reader.join().unwrap_or_default();
        let _ = stderr_reader.join();
        *self.pid.lock().unwrap_or_else(|error| error.into_inner()) = None;
        result?;
        if output.len() > MAX_JSON_BYTES {
            return Err(LocalAsrError::OutputTooLarge);
        }
        String::from_utf8(output).map_err(|_| LocalAsrError::InvalidOutput)
    }

    fn cancel(&self) {
        // The wait loop observes the cancellation flag. Killing here would race
        // with `try_wait`; the loop owns the child and performs the kill.
    }
}

#[derive(Debug, Clone)]
pub struct CancelFlag(Arc<AtomicBool>);

impl Default for CancelFlag {
    fn default() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }
}

impl CancelFlag {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn reset(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Local ASR client. Cloning shares the runner and cancellation flag.
#[derive(Clone)]
pub struct LocalAsrClient {
    config: Arc<LocalAsrConfig>,
    runner: Arc<dyn WhisperRunner>,
    cancel: CancelFlag,
}

impl LocalAsrClient {
    pub fn new(config: LocalAsrConfig) -> Self {
        Self {
            config: Arc::new(config),
            runner: Arc::new(ProcessRunner::default()),
            cancel: CancelFlag::default(),
        }
    }

    pub fn from_model(
        model_id: &str,
        app_data: &Path,
        whisper_override: Option<&str>,
        threads_override: Option<&str>,
    ) -> Result<Self, LocalAsrError> {
        Ok(Self::new(LocalAsrConfig::from_model(
            model_id,
            app_data,
            whisper_override,
            threads_override,
        )?))
    }

    /// Test constructor with an injected runner.
    pub fn with_runner(config: LocalAsrConfig, runner: Arc<dyn WhisperRunner>) -> Self {
        Self {
            config: Arc::new(config),
            runner,
            cancel: CancelFlag::default(),
        }
    }

    pub fn model_id(&self) -> &str {
        &self.config.model_id
    }

    pub fn model_path(&self) -> &Path {
        &self.config.model
    }

    pub fn engine_path(&self) -> &Path {
        &self.config.engine
    }

    /// Ask an in-flight process to stop. The queue calls this from the cancel
    /// command; the worker observes the flag on its next poll.
    pub fn cancel(&self) {
        self.cancel.cancel();
        self.runner.cancel();
    }

    pub fn transcribe(
        &self,
        audio: &Path,
        language: Option<&str>,
    ) -> Result<Transcription, LocalAsrError> {
        let metadata = std::fs::symlink_metadata(audio).map_err(|_| LocalAsrError::AudioMissing)?;
        if !metadata.file_type().is_file() || metadata.len() == 0 {
            return Err(LocalAsrError::AudioMissing);
        }
        let offset_ms = leading_silence_ms(audio)?;
        let duration_ms = wav_duration_ms(audio)?;
        self.cancel.reset();
        let json = self
            .runner
            .run(&self.config, audio, language, self.cancel.0.as_ref())?;
        parse_output(&json, &self.config.model_id, offset_ms, Some(duration_ms))
    }
}

/// First sample above the silence threshold, in milliseconds.
///
/// whisper.cpp starts its timeline at the first speech frame and does not emit
/// a leading-silence segment. The normalized WAV still has absolute time, so
/// this offset is added to every word before alignment.
pub fn leading_silence_ms(path: &Path) -> Result<i64, LocalAsrError> {
    let mut reader = hound::WavReader::open(path).map_err(|_| LocalAsrError::AudioInvalid)?;
    let spec = reader.spec();
    if spec.channels != 1 || spec.sample_rate != 16_000 {
        return Err(LocalAsrError::AudioInvalid);
    }
    let rate = i64::from(spec.sample_rate);
    match spec.sample_format {
        hound::SampleFormat::Int => {
            for (index, sample) in reader.samples::<i16>().enumerate() {
                let sample = sample.map_err(|_| LocalAsrError::AudioInvalid)?;
                if f32::from(sample).abs() / 32768.0 > SILENCE_THRESHOLD {
                    return Ok(index as i64 * 1000 / rate);
                }
            }
        }
        hound::SampleFormat::Float => {
            for (index, sample) in reader.samples::<f32>().enumerate() {
                let sample = sample.map_err(|_| LocalAsrError::AudioInvalid)?;
                if sample.abs() > SILENCE_THRESHOLD {
                    return Ok(index as i64 * 1000 / rate);
                }
            }
        }
    }
    Ok(0)
}

fn wav_duration_ms(path: &Path) -> Result<i64, LocalAsrError> {
    let reader = hound::WavReader::open(path).map_err(|_| LocalAsrError::AudioInvalid)?;
    let spec = reader.spec();
    if spec.channels != 1 || spec.sample_rate != 16_000 {
        return Err(LocalAsrError::AudioInvalid);
    }
    Ok(reader.duration() as i64 * 1000 / i64::from(spec.sample_rate))
}

#[derive(Debug, Deserialize)]
struct WireRoot {
    #[serde(default)]
    transcription: Vec<WireSegment>,
    #[serde(default)]
    result: Option<WireResult>,
}

#[derive(Debug, Deserialize)]
struct WireResult {
    #[serde(default)]
    language: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
struct WireOffsets {
    #[serde(default)]
    from: i64,
    #[serde(default)]
    to: i64,
}

#[derive(Debug, Deserialize)]
struct WireSegment {
    #[serde(default)]
    offsets: Option<WireOffsets>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    tokens: Vec<WireToken>,
}

#[derive(Debug, Deserialize)]
struct WireToken {
    #[serde(default)]
    offsets: Option<WireOffsets>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    p: Option<f32>,
}

fn is_special_token(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.starts_with('[') && trimmed.ends_with(']')
}

fn add_offset(value: i64, offset: i64) -> i64 {
    value.saturating_add(offset).max(0)
}

fn clamp_confidence(value: Option<f32>) -> Option<f64> {
    value
        .filter(|value| value.is_finite())
        .map(|value| f64::from(value.clamp(0.0, 1.0)))
}

#[derive(Default)]
struct WordBuilder {
    text: String,
    start: i64,
    end: i64,
    probabilities: Vec<f32>,
}

impl WordBuilder {
    fn push(&mut self, text: &str, start: i64, end: i64, probability: Option<f32>) {
        if self.text.is_empty() {
            self.start = start;
        }
        self.text.push_str(text);
        self.end = end;
        if let Some(probability) = probability {
            self.probabilities.push(probability);
        }
    }

    fn finish(self) -> Option<Word> {
        let text = self.text.trim().to_string();
        if text.is_empty() {
            return None;
        }
        let start = self.start.max(0);
        let mut end = self.end.max(0);
        if end < start {
            end = start;
        }
        let confidence = if self.probabilities.is_empty() {
            None
        } else {
            clamp_confidence(Some(
                self.probabilities.iter().sum::<f32>() / self.probabilities.len() as f32,
            ))
        };
        Some(Word {
            text,
            start_ms: start,
            end_ms: end,
            confidence,
            speakers: Vec::new(),
        })
    }
}

/// Parse `whisper-cli -ojf -of -` output into the domain `Transcription`.
pub fn parse_output(
    json: &str,
    model_id: &str,
    offset_ms: i64,
    duration_ms: Option<i64>,
) -> Result<Transcription, LocalAsrError> {
    let root: WireRoot = serde_json::from_str(json).map_err(|_| LocalAsrError::InvalidOutput)?;
    let mut full_text = Vec::new();
    let mut words = Vec::new();
    let mut segments = Vec::new();

    for segment in &root.transcription {
        let offsets = segment.offsets.unwrap_or(WireOffsets { from: 0, to: 0 });
        let segment_start = add_offset(offsets.from, offset_ms);
        let segment_end = add_offset(offsets.to, offset_ms).max(segment_start);
        let segment_text = segment.text.trim().to_string();

        let mut current = WordBuilder::default();
        for token in &segment.tokens {
            if token.text.is_empty() || is_special_token(&token.text) {
                continue;
            }
            let token_offsets = token.offsets.unwrap_or(offsets);
            let start = add_offset(token_offsets.from, offset_ms);
            let end = add_offset(token_offsets.to, offset_ms).max(start);
            let starts_word = token.text.chars().next().is_some_and(char::is_whitespace)
                || current.text.is_empty();
            if starts_word
                && !current.text.is_empty()
                && let Some(word) = std::mem::take(&mut current).finish()
            {
                words.push(word);
            }
            current.push(&token.text, start, end, token.p);
        }
        if let Some(word) = current.finish() {
            words.push(word);
        }

        if !segment_text.is_empty() {
            full_text.push(segment_text.clone());
        }
        if !segment
            .tokens
            .iter()
            .any(|token| !token.text.is_empty() && !is_special_token(&token.text))
            && !segment_text.is_empty()
        {
            segments.push(AsrSegment {
                start_ms: segment_start,
                end_ms: segment_end,
                text: segment_text,
            });
        }
    }

    // A zero-length token at the start of a word borrows the next word's
    // start (or one millisecond for the last word). Then clamp every start to
    // the previous end so words never overlap after that repair.
    for index in 0..words.len() {
        if words[index].end_ms <= words[index].start_ms {
            let next_start = words
                .get(index + 1)
                .map(|word| word.start_ms)
                .filter(|start| *start > words[index].start_ms);
            words[index].end_ms = next_start.unwrap_or(words[index].start_ms + 1);
        }
    }
    for index in 1..words.len() {
        let previous_end = words[index - 1].end_ms;
        if words[index].start_ms < previous_end {
            words[index].start_ms = previous_end;
        }
        if words[index].end_ms < words[index].start_ms {
            words[index].end_ms = words[index].start_ms;
        }
    }

    let text = if full_text.is_empty() {
        words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        full_text.join(" ")
    };

    Ok(Transcription {
        text,
        language: root.result.and_then(|result| result.language),
        duration_ms,
        word_timestamps: !words.is_empty(),
        words,
        segments,
        provider: LOCAL_PROVIDER.to_string(),
        model: model_id.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write_wav(path: &Path, silence_ms: u32, tone_ms: u32) {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).expect("wav");
        for _ in 0..silence_ms * 16 {
            writer.write_sample(0_i16).expect("silence");
        }
        for index in 0..tone_ms * 16 {
            let value = if (index / 160) % 2 == 0 {
                8_000
            } else {
                -8_000
            };
            writer.write_sample(value).expect("tone");
        }
        writer.finalize().expect("finalize");
    }

    struct FakeRunner {
        json: &'static str,
        cancelled: Arc<AtomicBool>,
    }

    impl WhisperRunner for FakeRunner {
        fn run(
            &self,
            _config: &LocalAsrConfig,
            _audio: &Path,
            _language: Option<&str>,
            cancel: &AtomicBool,
        ) -> Result<String, LocalAsrError> {
            if cancel.load(Ordering::SeqCst) {
                return Err(LocalAsrError::Cancelled);
            }
            if self.cancelled.load(Ordering::SeqCst) {
                return Err(LocalAsrError::Cancelled);
            }
            Ok(self.json.to_string())
        }

        fn cancel(&self) {
            self.cancelled.store(true, Ordering::SeqCst);
        }
    }

    fn config(temp: &TempDir) -> LocalAsrConfig {
        LocalAsrConfig {
            engine: temp.path().join("engine"),
            model: temp.path().join("model.bin"),
            model_id: "whisper-tiny".to_string(),
            threads: 1,
            timeout: Duration::from_secs(5),
        }
    }

    fn client(temp: &TempDir, json: &'static str) -> LocalAsrClient {
        let runner = FakeRunner {
            json,
            cancelled: Arc::new(AtomicBool::new(false)),
        };
        LocalAsrClient::with_runner(config(temp), Arc::new(runner))
    }

    const GOOD_JSON: &str = r#"{
        "result": {"language": "en"},
        "transcription": [{
            "offsets": {"from": 0, "to": 2000},
            "text": " Hello world.",
            "tokens": [
                {"offsets": {"from": 0, "to": 0}, "text": "[_BEG_]"},
                {"offsets": {"from": 0, "to": 300}, "text": " Hello", "p": 0.8},
                {"offsets": {"from": 0, "to": 0}, "text": " world", "p": 0.6},
                {"offsets": {"from": 700, "to": 900}, "text": ".", "p": 0.9},
                {"offsets": {"from": 2000, "to": 2000}, "text": "[_TT_100]"}
            ]
        }]
    }"#;

    #[test]
    fn parser_merges_tokens_filters_special_and_fixes_zero_length() {
        let transcript = parse_output(GOOD_JSON, "whisper-tiny", 0, Some(2000)).expect("parse");
        assert_eq!(transcript.provider, "local-whisper");
        assert_eq!(transcript.model, "whisper-tiny");
        assert_eq!(transcript.language.as_deref(), Some("en"));
        assert!(transcript.word_timestamps);
        assert_eq!(transcript.text, "Hello world.");
        assert_eq!(transcript.words.len(), 2);
        assert!(transcript.words[0].end_ms <= transcript.words[1].start_ms);
        assert_eq!(transcript.words[0].text, "Hello");
        assert_eq!(transcript.words[1].text, "world.");
        assert!(transcript.words[1].end_ms > transcript.words[1].start_ms);
        assert!(transcript.words[0].confidence.is_some());
    }

    #[test]
    fn parser_falls_back_to_segments_without_tokens() {
        let json = r#"{"transcription":[{"offsets":{"from":100,"to":900},"text":" fallback"}]}"#;
        let transcript = parse_output(json, "whisper-tiny", 0, None).expect("parse");
        assert!(transcript.words.is_empty());
        assert!(!transcript.word_timestamps);
        assert_eq!(transcript.segments.len(), 1);
        assert_eq!(transcript.segments[0].start_ms, 100);
    }

    #[test]
    fn parser_rejects_invalid_json() {
        assert_eq!(
            parse_output("not json", "whisper-tiny", 0, None).expect_err("invalid"),
            LocalAsrError::InvalidOutput
        );
    }

    #[test]
    fn leading_silence_is_added_to_words_and_segments() {
        let temp = TempDir::new().expect("temp");
        let audio = temp.path().join("audio.wav");
        write_wav(&audio, 1500, 500);
        assert_eq!(leading_silence_ms(&audio).expect("silence"), 1500);

        let transcript = client(&temp, GOOD_JSON)
            .transcribe(&audio, Some("en"))
            .expect("transcribe");
        assert_eq!(transcript.words[0].start_ms, 1500);
        assert_eq!(transcript.words[1].start_ms, 1800);
        assert_eq!(transcript.words[1].end_ms, 2400);
        assert!(transcript.words[0].end_ms <= transcript.words[1].start_ms);
    }

    #[test]
    fn missing_audio_and_cancel_are_typed() {
        let temp = TempDir::new().expect("temp");
        let audio = temp.path().join("audio.wav");
        let client = client(&temp, GOOD_JSON);
        assert_eq!(
            client.transcribe(&audio, None).expect_err("missing audio"),
            LocalAsrError::AudioMissing
        );
        client.cancel();
        write_wav(&audio, 0, 100);
        assert_eq!(
            client.transcribe(&audio, None).expect_err("cancelled"),
            LocalAsrError::Cancelled
        );
    }

    #[test]
    fn engine_and_model_resolution_do_not_leak_paths() {
        let temp = TempDir::new().expect("temp");
        assert_eq!(
            LocalAsrConfig::from_model("whisper-tiny", temp.path(), None, None).expect_err("model"),
            LocalAsrError::ModelMissing
        );

        let definition = catalog::find("whisper-tiny").expect("catalog");
        let model = catalog::model_path(temp.path(), &definition.id).expect("path");
        fs::create_dir_all(model.parent().expect("parent")).expect("dir");
        let file = fs::File::create(&model).expect("model");
        file.set_len(definition.size).expect("size");
        drop(file);
        catalog::write_marker(temp.path(), definition).expect("marker");
        assert_eq!(
            LocalAsrConfig::from_model("whisper-tiny", temp.path(), None, None)
                .expect_err("engine"),
            LocalAsrError::EngineMissing
        );

        let engine = temp.path().join("meetingmemory-whisper");
        fs::write(&engine, b"fake").expect("engine");
        assert!(
            LocalAsrConfig::from_model("whisper-tiny", temp.path(), engine.to_str(), Some("1"))
                .is_ok()
        );

        fs::write(&model, b"short").expect("corrupt");
        assert_eq!(
            LocalAsrConfig::from_model("whisper-tiny", temp.path(), engine.to_str(), None)
                .expect_err("corrupt"),
            LocalAsrError::ModelCorrupt
        );
        assert_eq!(LocalAsrError::ModelMissing.code(), "asr_model_missing");
    }
}

#[cfg(test)]
mod alignment_tests {
    use super::*;
    use crate::align::{AlignmentSource, align_transcription};
    use crate::diarize::{Diarization, DiarizationModel, DiarizationStats, Turn};

    const JSON: &str = r#"{"transcription":[{"offsets":{"from":0,"to":2000},"text":" hello world","tokens":[{"offsets":{"from":0,"to":300},"text":" hello","p":0.8},{"offsets":{"from":300,"to":900},"text":" world","p":0.7}]}]}"#;

    #[test]
    fn local_words_feed_the_existing_alignment() {
        let transcript = parse_output(JSON, "whisper-tiny", 0, Some(2000)).expect("parse");
        let diarization = Diarization {
            duration_ms: 2000,
            turns: vec![
                Turn {
                    start_ms: 0,
                    end_ms: 1000,
                    local_label: "SPK_00".to_string(),
                },
                Turn {
                    start_ms: 1000,
                    end_ms: 2000,
                    local_label: "SPK_01".to_string(),
                },
            ],
            clusters: Vec::new(),
            model: DiarizationModel {
                segmentation_model: "synthetic".to_string(),
                embedding_model: "synthetic".to_string(),
                model_version: "1".to_string(),
                dim: 2,
            },
            stats: DiarizationStats {
                duration_ms: 2000,
                segments: 0,
                clusters: 0,
                segmentation_ms: 0,
                clustering_ms: 0,
                total_ms: 0,
            },
        };
        let alignment = align_transcription(&transcript, &diarization).expect("align");
        assert_eq!(alignment.stats.source, AlignmentSource::Words);
        assert!(!alignment.segments.is_empty());
        assert!(
            alignment
                .segments
                .iter()
                .all(|segment| segment.local_label.starts_with("SPK_"))
        );
    }
}

#[cfg(all(test, unix))]
mod process_tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use tempfile::TempDir;

    fn audio(temp: &TempDir) -> PathBuf {
        let path = temp.path().join("audio.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).expect("wav");
        for _ in 0..1600 {
            writer.write_sample(8000_i16).expect("sample");
        }
        writer.finalize().expect("finalize");
        path
    }

    fn config(temp: &TempDir, script: &Path) -> LocalAsrConfig {
        LocalAsrConfig {
            engine: script.to_path_buf(),
            model: temp.path().join("model.bin"),
            model_id: "whisper-tiny".to_string(),
            threads: 1,
            timeout: Duration::from_secs(5),
        }
    }

    fn script(temp: &TempDir, body: &str) -> PathBuf {
        let path = temp.path().join("fake-whisper");
        fs::write(&path, body).expect("script");
        let mut permissions = fs::metadata(&path).expect("metadata").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&path, permissions).expect("chmod");
        path
    }

    #[test]
    fn process_runner_reads_json_from_stdout() {
        let temp = TempDir::new().expect("temp");
        let script = script(
            &temp,
            "#!/bin/sh\ncat <<'EOF'\n{\"transcription\":[{\"offsets\":{\"from\":0,\"to\":100},\"text\":\" hello\",\"tokens\":[{\"offsets\":{\"from\":0,\"to\":100},\"text\":\" hello\"}]}]}\nEOF\n",
        );
        let client = LocalAsrClient::new(config(&temp, &script));
        let transcript = client
            .transcribe(&audio(&temp), Some("en"))
            .expect("transcribe");
        assert_eq!(transcript.provider, "local-whisper");
        assert_eq!(transcript.words[0].text, "hello");
    }

    #[test]
    fn process_runner_maps_nonzero_exit_to_engine_failure() {
        let temp = TempDir::new().expect("temp");
        let script = script(&temp, "#!/bin/sh\nexit 3\n");
        let client = LocalAsrClient::new(config(&temp, &script));
        assert_eq!(
            client.transcribe(&audio(&temp), None).expect_err("failed"),
            LocalAsrError::ProcessFailed
        );
    }
}

#[cfg(all(test, unix))]
mod real_engine_tests {
    use super::*;

    /// Manual release smoke. Run with:
    /// `MEETINGMEMORY_WHISPER=... MEETINGMEMORY_WHISPER_SMOKE_MODEL=...
    ///  MEETINGMEMORY_WHISPER_SMOKE_AUDIO=... cargo test -- --ignored`
    #[test]
    #[ignore = "requires a built whisper-cli and a ggml model"]
    fn real_engine_smoke() {
        let engine = std::env::var("MEETINGMEMORY_WHISPER").expect("engine");
        let model = std::env::var("MEETINGMEMORY_WHISPER_SMOKE_MODEL").expect("model");
        let audio = std::env::var("MEETINGMEMORY_WHISPER_SMOKE_AUDIO").expect("audio");
        let config = LocalAsrConfig {
            engine: PathBuf::from(engine),
            model: PathBuf::from(model),
            model_id: "whisper-small".to_string(),
            threads: 4,
            timeout: Duration::from_secs(120),
        };
        let transcript = LocalAsrClient::new(config)
            .transcribe(Path::new(&audio), Some("en"))
            .expect("transcribe");
        assert!(transcript.word_timestamps);
        assert!(!transcript.words.is_empty());
        assert_eq!(transcript.provider, "local-whisper");
    }
}
