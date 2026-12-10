//! External transcript contract (schema v2).
//!
//! These types are the on-disk JSON format, not a WebView DTO. They are
//! serialized with snake_case names and deliberately never contain audio
//! paths, embeddings, candidates, SQL, or runtime configuration.
//!
//! `Debug` is implemented manually for the aggregate types so incidental
//! logging cannot leak transcript text or speaker names.

use std::fmt;

use serde::Serialize;

use crate::db::models::SpeakerStatus;

/// Complete `transcript.json` document.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct TranscriptExport {
    pub version: u32,
    pub exported_at: String,
    pub generator: Generator,
    pub meeting: MeetingExport,
    pub speakers: Vec<SpeakerExport>,
    pub segments: Vec<SegmentExport>,
}

/// Which application and models produced the export.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct Generator {
    pub app: String,
    pub app_version: String,
    pub asr: Option<AsrInfo>,
    pub diarization: Option<DiarizationInfo>,
    pub embedding: EmbeddingInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct AsrInfo {
    pub provider: String,
    pub model: String,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct DiarizationInfo {
    pub model: String,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct EmbeddingInfo {
    pub model: String,
    pub version: String,
    pub dim: i64,
}

/// Meeting metadata included in the export.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct MeetingExport {
    pub id: String,
    pub title: Option<String>,
    pub date: Option<String>,
    pub started_at: Option<String>,
    pub duration_ms: i64,
    pub language: Option<String>,
}

/// One active meeting-local speaker cluster.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SpeakerExport {
    pub local_label: String,
    pub id: Option<String>,
    pub name: Option<String>,
    pub status: SpeakerStatus,
    pub speech_ms: i64,
    pub confidence: Option<f64>,
    pub suggested_id: Option<String>,
    pub profile_id: Option<String>,
}

/// One transcript segment with its word timestamps.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SegmentExport {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub speakers: Vec<SegmentSpeakerExport>,
    /// Two or more voices were active in this interval.
    pub overlap: bool,
    pub status: SegmentStatus,
    pub words: Vec<WordExport>,
}

/// One speaker attributed to a segment.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct SegmentSpeakerExport {
    /// Linked person or the best review candidate. `null` only when neither
    /// exists.
    pub person_id: Option<String>,
    pub name: Option<String>,
    pub similarity: Option<f64>,
    /// The person is a review candidate, not an assigned identity.
    pub suggested: bool,
    /// Similarity is below `score_review`; the consumer should warn.
    pub below_threshold: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentStatus {
    Ok,
    UnknownSpeaker,
    Unintelligible,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct WordExport {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub confidence: Option<f64>,
}

impl fmt::Debug for TranscriptExport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TranscriptExport")
            .field("version", &self.version)
            .field("exported_at", &self.exported_at)
            .field("generator", &self.generator)
            .field("meeting_id", &self.meeting.id)
            .field("speakers", &self.speakers.len())
            .field("segments", &self.segments.len())
            .finish()
    }
}

impl fmt::Debug for MeetingExport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MeetingExport")
            .field("id", &self.id)
            .field("duration_ms", &self.duration_ms)
            .field("started_at", &self.started_at)
            .field("language", &self.language)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for SpeakerExport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpeakerExport")
            .field("local_label", &self.local_label)
            .field("id", &self.id)
            .field("status", &self.status)
            .field("speech_ms", &self.speech_ms)
            .field("confidence", &self.confidence)
            .field("profile_id", &self.profile_id)
            .finish()
    }
}

impl fmt::Debug for SegmentExport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SegmentExport")
            .field("start_ms", &self.start_ms)
            .field("end_ms", &self.end_ms)
            .field("speakers", &self.speakers.len())
            .field("overlap", &self.overlap)
            .field("status", &self.status)
            .field("words", &self.words.len())
            .finish()
    }
}
