mod error;
mod probe;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::db::codec::validate_meeting_id;
use crate::settings::EnvSettings;

/// Explicit ffmpeg/ffprobe overrides for development and advanced setups.
pub const ENV_FFMPEG: &str = "MEETINGMEMORY_FFMPEG";
pub const ENV_FFPROBE: &str = "MEETINGMEMORY_FFPROBE";

pub use error::{AudioError, AudioResult};

/// Result of a successful import. The caller persists the path and duration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedAudio {
    pub output_path: PathBuf,
    pub duration_ms: i64,
    pub source_format: String,
    pub source_codec: String,
}

/// Paths to the external ffmpeg tools.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioTools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Default for AudioTools {
    fn default() -> Self {
        Self {
            ffmpeg: PathBuf::from("ffmpeg"),
            ffprobe: PathBuf::from("ffprobe"),
        }
    }
}

impl AudioTools {
    pub fn new(ffmpeg: impl Into<PathBuf>, ffprobe: impl Into<PathBuf>) -> Self {
        Self {
            ffmpeg: ffmpeg.into(),
            ffprobe: ffprobe.into(),
        }
    }

    /// Resolve tools in this order: explicit environment override, a binary
    /// next to the running executable (bundled by Tauri as `externalBin`), then
    /// the bare name so the operating system searches `PATH`.
    pub fn discover(env: &EnvSettings) -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf));
        Self::discover_with(env, exe_dir.as_deref())
    }

    fn discover_with(env: &EnvSettings, exe_dir: Option<&Path>) -> Self {
        Self {
            ffmpeg: discover_tool(
                env.get(ENV_FFMPEG).as_deref(),
                "ffmpeg",
                &["meetingmemory-ffmpeg", "ffmpeg"],
                exe_dir,
            ),
            ffprobe: discover_tool(
                env.get(ENV_FFPROBE).as_deref(),
                "ffprobe",
                &["meetingmemory-ffprobe", "ffprobe"],
                exe_dir,
            ),
        }
    }
}

fn discover_tool(
    override_path: Option<&str>,
    fallback_name: &str,
    sibling_names: &[&str],
    exe_dir: Option<&Path>,
) -> PathBuf {
    if let Some(value) = override_path
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return PathBuf::from(value);
    }
    if let Some(directory) = exe_dir {
        for name in sibling_names {
            let file_name = if cfg!(windows) {
                format!("{name}.exe")
            } else {
                (*name).to_string()
            };
            let candidate = directory.join(file_name);
            if is_executable_file(&candidate) {
                return candidate;
            }
        }
    }
    PathBuf::from(fallback_name)
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() || metadata.len() == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    true
}

/// Imports local media into `<base_dir>/audio/<meeting_id>.wav`.
///
/// The importer never touches the source file and never writes to the database.
#[derive(Debug, Clone)]
pub struct AudioImporter {
    base_dir: PathBuf,
    tools: AudioTools,
}

impl AudioImporter {
    pub fn new(base_dir: impl Into<PathBuf>) -> Self {
        Self::with_tools(base_dir, AudioTools::discover(&EnvSettings::from_process()))
    }

    pub fn with_tools(base_dir: impl Into<PathBuf>, tools: AudioTools) -> Self {
        Self {
            base_dir: base_dir.into(),
            tools,
        }
    }

    pub fn audio_dir(&self) -> PathBuf {
        self.base_dir.join("audio")
    }

    /// Application data root. Voice examples live in `voices/` under it, but
    /// retention never scans or deletes that directory.
    pub fn app_data_dir(&self) -> &Path {
        &self.base_dir
    }

    /// Probe the source, normalize it to mono/16 kHz PCM WAV, verify the
    /// output, and move it into place atomically.
    pub fn import(&self, source: &Path, meeting_id: &str) -> AudioResult<ImportedAudio> {
        validate_meeting_id(meeting_id)
            .map_err(|error| AudioError::InvalidMeetingId(error.to_string()))?;

        let source = fs::canonicalize(source).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                AudioError::SourceNotFound
            } else {
                AudioError::Io(error)
            }
        })?;
        let source_meta = fs::metadata(&source)?;
        if !source_meta.is_file() {
            return Err(AudioError::SourceNotFile);
        }
        if source_meta.len() == 0 {
            return Err(AudioError::SourceEmpty);
        }

        let audio_dir = self.audio_dir();
        fs::create_dir_all(&audio_dir)?;

        let destination = audio_dir.join(format!("{meeting_id}.wav"));
        if destination.try_exists()? {
            return Err(AudioError::OutputExists {
                meeting_id: meeting_id.to_string(),
            });
        }

        let source_probe = probe::probe(&self.tools.ffprobe, &source)?;
        let temporary = audio_dir.join(format!("{meeting_id}.wav.part"));
        remove_if_exists(&temporary)?;

        let result = self.run_ffmpeg(&source, &temporary);
        if let Err(error) = result {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }

        let output_meta = fs::metadata(&temporary)?;
        if !output_meta.is_file() || output_meta.len() <= 44 {
            let _ = fs::remove_file(&temporary);
            return Err(AudioError::InvalidOutput {
                details: "the normalized file is missing or too small".to_string(),
            });
        }

        let normalized = match probe::probe(&self.tools.ffprobe, &temporary) {
            Ok(probe) => probe,
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                return Err(error);
            }
        };
        if let Err(error) = validate_normalized(&normalized) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }

        if let Err(error) = fs::rename(&temporary, &destination) {
            let _ = fs::remove_file(&temporary);
            return Err(error.into());
        }

        Ok(ImportedAudio {
            output_path: destination,
            duration_ms: source_probe.duration_ms,
            source_format: source_probe.format_name,
            source_codec: source_probe.codec_name,
        })
    }

    fn run_ffmpeg(&self, source: &Path, temporary: &Path) -> AudioResult<()> {
        let output = Command::new(&self.tools.ffmpeg)
            .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"])
            .arg("-i")
            .arg(source)
            .args([
                "-vn",
                "-ac",
                "1",
                "-ar",
                "16000",
                "-c:a",
                "pcm_s16le",
                "-f",
                "wav",
            ])
            .arg(temporary)
            .output()
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    AudioError::ToolMissing { tool: "ffmpeg" }
                } else {
                    AudioError::Io(error)
                }
            })?;

        if !output.status.success() {
            return Err(AudioError::ToolFailed {
                tool: "ffmpeg",
                code: output.status.code(),
                details: sanitize_tool_output(&output.stderr, &[source, temporary]),
            });
        }
        Ok(())
    }
}

fn remove_if_exists(path: &Path) -> AudioResult<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn validate_normalized(probe: &probe::AudioProbe) -> AudioResult<()> {
    if probe.codec_name != "pcm_s16le" {
        return Err(AudioError::InvalidOutput {
            details: format!("expected pcm_s16le, got {}", probe.codec_name),
        });
    }
    if probe.sample_rate != Some(16_000) {
        return Err(AudioError::InvalidOutput {
            details: format!("expected 16000 Hz, got {:?}", probe.sample_rate),
        });
    }
    if probe.channels != Some(1) {
        return Err(AudioError::InvalidOutput {
            details: format!("expected 1 channel, got {:?}", probe.channels),
        });
    }
    Ok(())
}

/// Replace known paths in tool output and cap its length. ffmpeg/ffprobe
/// diagnostics must never leak absolute user paths.
pub(crate) fn sanitize_tool_output(raw: &[u8], paths: &[&Path]) -> String {
    let mut text = String::from_utf8_lossy(raw).into_owned();
    for path in paths {
        if let Some(value) = path.to_str()
            && !value.is_empty()
        {
            text = text.replace(value, "<path>");
        }
    }
    let trimmed: String = text.trim().chars().take(600).collect();
    if trimmed.is_empty() {
        "no diagnostic output".to_string()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn tools_available() -> bool {
        ["ffmpeg", "ffprobe"].iter().all(|tool| {
            Command::new(tool)
                .arg("-version")
                .output()
                .map(|output| output.status.success())
                .unwrap_or(false)
        })
    }

    fn write_synthetic_wav(path: &Path) {
        const SAMPLE_RATE: u32 = 8_000;
        const CHANNELS: u16 = 2;
        const FRAMES: u32 = 4_000;
        let data_len = FRAMES * u32::from(CHANNELS) * 2;

        let mut file = fs::File::create(path).expect("create wav");
        file.write_all(b"RIFF").expect("riff");
        file.write_all(&(36 + data_len).to_le_bytes())
            .expect("riff size");
        file.write_all(b"WAVEfmt ").expect("wave fmt");
        file.write_all(&16_u32.to_le_bytes()).expect("fmt size");
        file.write_all(&1_u16.to_le_bytes()).expect("pcm");
        file.write_all(&CHANNELS.to_le_bytes()).expect("channels");
        file.write_all(&SAMPLE_RATE.to_le_bytes()).expect("rate");
        file.write_all(&(SAMPLE_RATE * u32::from(CHANNELS) * 2).to_le_bytes())
            .expect("byte rate");
        file.write_all(&(CHANNELS * 2).to_le_bytes())
            .expect("block align");
        file.write_all(&16_u16.to_le_bytes()).expect("bits");
        file.write_all(b"data").expect("data");
        file.write_all(&data_len.to_le_bytes()).expect("data size");

        for frame in 0..FRAMES {
            let time = frame as f32 / SAMPLE_RATE as f32;
            let value =
                ((time * 440.0 * std::f32::consts::TAU).sin() * 0.25 * f32::from(i16::MAX)) as i16;
            let bytes = value.to_le_bytes();
            file.write_all(&bytes).expect("left");
            file.write_all(&bytes).expect("right");
        }
    }

    #[test]
    fn env_override_wins_over_sibling_and_path() {
        let directory = tempfile::tempdir().expect("tempdir");
        let override_tool = directory.path().join("custom-ffmpeg");
        fs::write(&override_tool, b"tool").expect("write");
        let env = EnvSettings::from_pairs([
            (ENV_FFMPEG, override_tool.to_str().unwrap()),
            (ENV_FFPROBE, "/custom/ffprobe"),
        ]);
        let tools = AudioTools::discover_with(&env, Some(directory.path()));
        assert_eq!(tools.ffmpeg, override_tool);
        assert_eq!(tools.ffprobe, PathBuf::from("/custom/ffprobe"));
    }

    #[test]
    fn sibling_binary_wins_over_path_and_symlinks_are_ignored() {
        let directory = tempfile::tempdir().expect("tempdir");
        let sibling = directory.path().join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        });
        fs::write(&sibling, b"tool").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&sibling, fs::Permissions::from_mode(0o755)).expect("mode");
        }
        let tools = AudioTools::discover_with(&EnvSettings::default(), Some(directory.path()));
        assert_eq!(tools.ffmpeg, sibling);
        assert_eq!(tools.ffprobe, PathBuf::from("ffprobe"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let link = directory.path().join("ffprobe");
            symlink(&sibling, &link).expect("symlink");
            let tools = AudioTools::discover_with(&EnvSettings::default(), Some(directory.path()));
            assert_eq!(tools.ffprobe, PathBuf::from("ffprobe"));
        }
    }

    #[test]
    fn packaged_prefixed_binary_wins_over_a_plain_sibling() {
        let directory = tempfile::tempdir().expect("tempdir");
        let plain = directory.path().join(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        });
        let packaged = directory.path().join(if cfg!(windows) {
            "meetingmemory-ffmpeg.exe"
        } else {
            "meetingmemory-ffmpeg"
        });
        fs::write(&plain, b"plain").expect("plain");
        fs::write(&packaged, b"packaged").expect("packaged");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&plain, fs::Permissions::from_mode(0o755)).expect("mode");
            fs::set_permissions(&packaged, fs::Permissions::from_mode(0o755)).expect("mode");
        }
        let tools = AudioTools::discover_with(&EnvSettings::default(), Some(directory.path()));
        assert_eq!(tools.ffmpeg, packaged);
    }

    #[test]
    fn missing_tool_error_has_no_absolute_path() {
        let error = AudioError::ToolMissing { tool: "ffmpeg" };
        let message = error.to_string();
        assert!(message.contains("MEETINGMEMORY_FFMPEG"));
        assert!(!message.contains("/home"));
    }

    #[test]
    fn sanitizer_removes_paths_and_caps_length() {
        let path = Path::new("/home/person/private/meeting.wav");
        let raw = b"failed to open /home/person/private/meeting.wav: no such file";
        let sanitized = sanitize_tool_output(raw, &[path]);
        assert!(!sanitized.contains("person"));
        assert!(sanitized.contains("<path>"));
        assert!(sanitized.len() <= 600);
    }

    #[test]
    fn importer_normalizes_to_mono_16k_pcm() {
        if !tools_available() {
            eprintln!("skipping ffmpeg integration test: tools are not available");
            return;
        }
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("input.wav");
        write_synthetic_wav(&source);
        let importer = AudioImporter::new(directory.path().join("appdata"));

        let imported = importer.import(&source, "meeting_01").expect("import");
        assert_eq!(
            imported.output_path,
            directory
                .path()
                .join("appdata")
                .join("audio")
                .join("meeting_01.wav")
        );
        assert!(imported.output_path.is_file());
        assert!((400..=600).contains(&imported.duration_ms));
        assert_eq!(imported.source_format, "wav");

        let output = probe::probe(Path::new("ffprobe"), &imported.output_path).expect("probe");
        assert_eq!(output.codec_name, "pcm_s16le");
        assert_eq!(output.sample_rate, Some(16_000));
        assert_eq!(output.channels, Some(1));
        assert!((400..=600).contains(&output.duration_ms));
    }

    #[test]
    fn repeated_import_does_not_overwrite() {
        if !tools_available() {
            eprintln!("skipping ffmpeg integration test: tools are not available");
            return;
        }
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("input.wav");
        write_synthetic_wav(&source);
        let importer = AudioImporter::new(directory.path().join("appdata"));

        let first = importer
            .import(&source, "meeting_01")
            .expect("first import");
        let original_len = fs::metadata(&first.output_path).expect("metadata").len();
        let error = importer
            .import(&source, "meeting_01")
            .expect_err("second import must fail");
        assert!(matches!(error, AudioError::OutputExists { .. }));
        assert_eq!(
            fs::metadata(&first.output_path).expect("metadata").len(),
            original_len
        );
    }

    #[test]
    fn invalid_inputs_are_rejected() {
        let directory = tempfile::tempdir().expect("tempdir");
        let importer = AudioImporter::new(directory.path().join("appdata"));

        assert!(matches!(
            importer.import(Path::new("/nonexistent/input.wav"), "meeting_01"),
            Err(AudioError::SourceNotFound)
        ));
        assert!(matches!(
            importer.import(directory.path(), "meeting_01"),
            Err(AudioError::SourceNotFile)
        ));

        let empty = directory.path().join("empty.wav");
        fs::File::create(&empty).expect("empty");
        assert!(matches!(
            importer.import(&empty, "meeting_01"),
            Err(AudioError::SourceEmpty)
        ));

        let source = directory.path().join("input.wav");
        write_synthetic_wav(&source);
        assert!(matches!(
            importer.import(&source, "../bad"),
            Err(AudioError::InvalidMeetingId(_))
        ));
    }

    #[test]
    fn non_media_file_fails_probe() {
        if !tools_available() {
            eprintln!("skipping ffmpeg integration test: tools are not available");
            return;
        }
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("input.wav");
        fs::write(&source, b"this is not media").expect("write");
        let importer = AudioImporter::new(directory.path().join("appdata"));

        let error = importer
            .import(&source, "meeting_01")
            .expect_err("invalid media must fail");
        assert!(matches!(error, AudioError::ProbeFailed { .. }));
    }
}
