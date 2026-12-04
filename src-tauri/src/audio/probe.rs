use std::path::Path;
use std::process::Command;

use serde::Deserialize;

use super::error::{AudioError, AudioResult};
use super::sanitize_tool_output;

/// Stable metadata read from `ffprobe`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AudioProbe {
    pub duration_ms: i64,
    pub format_name: String,
    pub codec_name: String,
    pub sample_rate: Option<i64>,
    pub channels: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct RawProbe {
    #[serde(default)]
    format: Option<RawFormat>,
    #[serde(default)]
    streams: Vec<RawStream>,
}

#[derive(Debug, Deserialize)]
struct RawFormat {
    #[serde(default)]
    format_name: Option<String>,
    #[serde(default)]
    duration: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawStream {
    #[serde(default)]
    codec_type: Option<String>,
    #[serde(default)]
    codec_name: Option<String>,
    #[serde(default)]
    sample_rate: Option<String>,
    #[serde(default)]
    channels: Option<i64>,
    #[serde(default)]
    duration: Option<String>,
}

/// Run `ffprobe` and parse its JSON output.
pub(crate) fn probe(ffprobe: &Path, source: &Path) -> AudioResult<AudioProbe> {
    let output = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(source)
        .output()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                AudioError::ToolMissing { tool: "ffprobe" }
            } else {
                AudioError::Io(error)
            }
        })?;

    if !output.status.success() {
        return Err(AudioError::ProbeFailed {
            details: sanitize_tool_output(&output.stderr, &[source]),
        });
    }

    let json = String::from_utf8_lossy(&output.stdout);
    parse_probe_json(&json)
}

/// Parse the subset of ffprobe JSON that the importer needs.
pub(crate) fn parse_probe_json(json: &str) -> AudioResult<AudioProbe> {
    let raw: RawProbe = serde_json::from_str(json)?;
    let stream = raw
        .streams
        .iter()
        .find(|stream| stream.codec_type.as_deref() == Some("audio"))
        .ok_or(AudioError::NoAudioStream)?;

    let duration = raw
        .format
        .as_ref()
        .and_then(|format| format.duration.as_deref())
        .or(stream.duration.as_deref())
        .ok_or(AudioError::DurationUnavailable)?;
    let duration_ms = parse_duration_ms(duration).ok_or(AudioError::DurationUnavailable)?;

    let format_name = raw
        .format
        .as_ref()
        .and_then(|format| format.format_name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    let codec_name = stream
        .codec_name
        .clone()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| AudioError::invalid("audio stream has no codec name"))?;
    let sample_rate = stream
        .sample_rate
        .as_deref()
        .and_then(|value| value.parse::<i64>().ok());
    let channels = stream.channels;

    Ok(AudioProbe {
        duration_ms,
        format_name,
        codec_name,
        sample_rate,
        channels,
    })
}

fn parse_duration_ms(value: &str) -> Option<i64> {
    let seconds: f64 = value.parse().ok()?;
    if !seconds.is_finite() || seconds <= 0.0 {
        return None;
    }
    let millis = (seconds * 1000.0).round();
    if !(1.0..=i64::MAX as f64).contains(&millis) {
        return None;
    }
    Some(millis as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "format": { "format_name": "wav", "duration": "1.234" },
        "streams": [
            { "codec_type": "video", "codec_name": "h264" },
            {
                "codec_type": "audio",
                "codec_name": "pcm_s16le",
                "sample_rate": "16000",
                "channels": 1
            }
        ]
    }"#;

    #[test]
    fn parses_audio_metadata() {
        let probe = parse_probe_json(SAMPLE).expect("parse");
        assert_eq!(probe.duration_ms, 1234);
        assert_eq!(probe.format_name, "wav");
        assert_eq!(probe.codec_name, "pcm_s16le");
        assert_eq!(probe.sample_rate, Some(16_000));
        assert_eq!(probe.channels, Some(1));
    }

    #[test]
    fn falls_back_to_stream_duration() {
        let json = r#"{
            "format": { "format_name": "matroska" },
            "streams": [
                { "codec_type": "audio", "codec_name": "opus", "duration": "2.5", "channels": 2 }
            ]
        }"#;
        let probe = parse_probe_json(json).expect("parse");
        assert_eq!(probe.duration_ms, 2500);
    }

    #[test]
    fn rejects_media_without_audio() {
        let json = r#"{
            "format": { "format_name": "mp4", "duration": "5" },
            "streams": [{ "codec_type": "video", "codec_name": "h264" }]
        }"#;
        assert!(matches!(
            parse_probe_json(json),
            Err(AudioError::NoAudioStream)
        ));
    }

    #[test]
    fn rejects_missing_or_invalid_duration() {
        let missing = r#"{
            "format": { "format_name": "wav" },
            "streams": [{ "codec_type": "audio", "codec_name": "pcm_s16le" }]
        }"#;
        assert!(matches!(
            parse_probe_json(missing),
            Err(AudioError::DurationUnavailable)
        ));

        let invalid = r#"{
            "format": { "format_name": "wav", "duration": "N/A" },
            "streams": [{ "codec_type": "audio", "codec_name": "pcm_s16le" }]
        }"#;
        assert!(matches!(
            parse_probe_json(invalid),
            Err(AudioError::DurationUnavailable)
        ));
    }

    #[test]
    fn rejects_invalid_json() {
        assert!(matches!(
            parse_probe_json("not json"),
            Err(AudioError::Json(_))
        ));
    }
}
