use serde::Deserialize;

use crate::db::models::Word;

use super::error::{AsrError, AsrResult};
use super::{AsrSegment, ParsedTranscription};

#[derive(Debug, Deserialize)]
pub(crate) struct VerboseJson {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    words: Vec<WireWord>,
    #[serde(default)]
    segments: Vec<WireSegment>,
}

#[derive(Debug, Deserialize)]
struct WireWord {
    #[serde(default, alias = "text")]
    word: Option<String>,
    #[serde(default)]
    start: Option<f64>,
    #[serde(default)]
    end: Option<f64>,
    #[serde(default, alias = "confidence")]
    probability: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct WireSegment {
    #[serde(default)]
    start: Option<f64>,
    #[serde(default)]
    end: Option<f64>,
    #[serde(default)]
    text: Option<String>,
}

/// Parse the subset of an OpenAI-compatible `verbose_json` response that the
/// pipeline needs. Plain `{"text": "..."}` responses are accepted too.
pub(crate) fn parse(json: &[u8]) -> AsrResult<ParsedTranscription> {
    let raw: VerboseJson = serde_json::from_slice(json)
        .map_err(|_| AsrError::InvalidResponse("response is not valid JSON".to_string()))?;
    convert(raw)
}

fn convert(raw: VerboseJson) -> AsrResult<ParsedTranscription> {
    let segments = raw
        .segments
        .iter()
        .filter_map(convert_segment)
        .collect::<Vec<_>>();

    let words = raw
        .words
        .iter()
        .filter_map(convert_word)
        .collect::<Vec<_>>();
    if !raw.words.is_empty() && words.is_empty() {
        return Err(AsrError::InvalidResponse(
            "response contains word timestamps but none are usable".to_string(),
        ));
    }

    let text = match raw.text {
        Some(text) => text.trim().to_string(),
        None => {
            let joined = segments
                .iter()
                .map(|segment| segment.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            if joined.trim().is_empty() {
                return Err(AsrError::InvalidResponse(
                    "response has no text or segments".to_string(),
                ));
            }
            joined
        }
    };

    Ok(ParsedTranscription {
        text,
        language: raw
            .language
            .map(|language| language.trim().to_string())
            .filter(|language| !language.is_empty()),
        duration_ms: raw.duration.and_then(seconds_to_ms),
        word_timestamps: !words.is_empty(),
        words,
        segments,
    })
}

fn convert_word(raw: &WireWord) -> Option<Word> {
    let text = raw.word.as_deref()?.trim();
    if text.is_empty() {
        return None;
    }
    let start_ms = seconds_to_ms(raw.start?)?;
    let end_ms = seconds_to_ms(raw.end?).unwrap_or(start_ms).max(start_ms);
    Some(Word {
        text: text.to_string(),
        start_ms,
        end_ms,
        confidence: raw
            .probability
            .filter(|value| value.is_finite() && (0.0..=1.0).contains(value)),
        speakers: Vec::new(),
    })
}

fn convert_segment(raw: &WireSegment) -> Option<AsrSegment> {
    let text = raw.text.as_deref()?.trim();
    if text.is_empty() {
        return None;
    }
    let start_ms = seconds_to_ms(raw.start?)?;
    let end_ms = seconds_to_ms(raw.end?).unwrap_or(start_ms).max(start_ms);
    Some(AsrSegment {
        start_ms,
        end_ms,
        text: text.to_string(),
    })
}

fn seconds_to_ms(value: f64) -> Option<i64> {
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    let millis = (value * 1000.0).round();
    if millis > i64::MAX as f64 {
        None
    } else {
        Some(millis as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_verbose_json_with_words() {
        let json = br#"{
            "task": "transcribe",
            "language": "ru",
            "duration": 12.5,
            "text": "Person A, test meeting.",
            "words": [
                {"word": "Person", "start": 0.0, "end": 0.42, "probability": 0.9},
                {"word": "A", "start": 0.5, "end": 0.6, "probability": 0.95}
            ],
            "segments": [
                {"id": 0, "start": 0.0, "end": 12.5, "text": "Person A, test meeting."}
            ]
        }"#;

        let parsed = parse(json).expect("parse");
        assert_eq!(parsed.text, "Person A, test meeting.");
        assert_eq!(parsed.language.as_deref(), Some("ru"));
        assert_eq!(parsed.duration_ms, Some(12_500));
        assert!(parsed.word_timestamps);
        assert_eq!(parsed.words.len(), 2);
        assert_eq!(parsed.words[0].text, "Person");
        assert_eq!(parsed.words[0].start_ms, 0);
        assert_eq!(parsed.words[0].end_ms, 420);
        assert_eq!(parsed.words[0].confidence, Some(0.9));
        assert_eq!(parsed.segments.len(), 1);
        assert_eq!(parsed.segments[0].end_ms, 12_500);
    }

    #[test]
    fn falls_back_to_segments_without_words() {
        let json = br#"{
            "duration": 3.4,
            "segments": [
                {"start": 0.0, "end": 1.2, "text": "Hello"},
                {"start": 1.2, "end": 3.4, "text": "world"}
            ]
        }"#;

        let parsed = parse(json).expect("parse");
        assert_eq!(parsed.text, "Hello world");
        assert!(!parsed.word_timestamps);
        assert!(parsed.words.is_empty());
        assert_eq!(parsed.segments.len(), 2);
    }

    #[test]
    fn accepts_plain_text_response() {
        let parsed = parse(br#"{"text": "Short note"}"#).expect("parse");
        assert_eq!(parsed.text, "Short note");
        assert!(!parsed.word_timestamps);
        assert!(parsed.segments.is_empty());
    }

    #[test]
    fn rejects_empty_response() {
        assert!(matches!(parse(br#"{}"#), Err(AsrError::InvalidResponse(_))));
        assert!(matches!(
            parse(b"not json"),
            Err(AsrError::InvalidResponse(_))
        ));
    }

    #[test]
    fn clamps_invalid_timings_and_skips_broken_words() {
        let json = br#"{
            "text": "ok",
            "words": [
                {"word": "bad", "start": -1.0, "end": 0.2},
                {"word": "good", "start": 0.5, "end": 0.2},
                {"word": "  ", "start": 0.6, "end": 0.7}
            ]
        }"#;

        let parsed = parse(json).expect("parse");
        assert_eq!(parsed.words.len(), 1);
        assert_eq!(parsed.words[0].text, "good");
        assert_eq!(parsed.words[0].start_ms, 500);
        assert_eq!(parsed.words[0].end_ms, 500);
    }

    #[test]
    fn rejects_response_where_all_words_are_broken() {
        let json = br#"{
            "text": "ok",
            "words": [{"word": "bad", "start": -1.0, "end": 0.2}]
        }"#;
        assert!(matches!(parse(json), Err(AsrError::InvalidResponse(_))));
    }
}
