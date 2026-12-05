//! Safe data-transfer objects for the WebView.
//!
//! These types deliberately expose only what the UI needs. Database paths,
//! embeddings, raw SQL, ASR endpoint configuration, and API keys never leave
//! Rust through this module. All JSON field names are `camelCase`.

use serde::Serialize;

use crate::db::models::{JobStatus, MeetingStatus, SpeakerStatus};

/// One row of the meeting list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingListItem {
    pub id: String,
    pub title: Option<String>,
    pub started_at: String,
    pub duration_ms: i64,
    pub status: MeetingStatus,
    pub language: Option<String>,
    pub audio_available: bool,
    pub job: Option<JobView>,
}

/// Queue state shown next to a meeting.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobView {
    pub status: JobStatus,
    pub progress: f64,
    pub attempts: i64,
    pub error: Option<String>,
    pub next_retry_at: Option<String>,
    /// `pending`/`running` or a `failed` job that is waiting for a retry.
    pub active: bool,
}

/// Meeting metadata shown in the detail card.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingView {
    pub id: String,
    pub title: Option<String>,
    pub started_at: String,
    pub duration_ms: i64,
    pub status: MeetingStatus,
    pub language: Option<String>,
    pub asr_provider: Option<String>,
    pub asr_model: Option<String>,
    pub audio_available: bool,
    pub audio_delete_after: Option<String>,
}

/// Playable excerpt range for a speaker cluster.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcerptView {
    pub start_ms: i64,
    pub end_ms: i64,
}

/// Whether a new person for this cluster may get a voice profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileEligibility {
    Eligible,
    SpeechTooShort,
    QualityTooLow,
    ModelMismatch,
}

/// One suggested person for `needs_review`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateView {
    pub person_id: String,
    pub name: Option<String>,
    pub score: f64,
}

/// A speaker cluster with its optional person link.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerView {
    pub id: String,
    pub local_label: String,
    pub person_id: Option<String>,
    pub profile_id: Option<String>,
    pub name: Option<String>,
    pub status: SpeakerStatus,
    pub confidence: Option<f64>,
    pub margin: Option<f64>,
    pub quality: f64,
    pub speech_ms: i64,
    pub color: Option<String>,
    pub candidates: Vec<CandidateView>,
    pub excerpt: Option<ExcerptView>,
    pub profile_eligibility: ProfileEligibility,
}

/// A compatible person offered by manual speaker search.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonMatchView {
    pub person_id: String,
    pub name: Option<String>,
    pub color: Option<String>,
    pub score: f64,
}

/// One transcript turn. Word-level timestamps stay in Rust.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentView {
    pub start_ms: i64,
    pub end_ms: i64,
    pub local_label: String,
    pub speaker_id: Option<String>,
    pub speaker_name: Option<String>,
    pub text: String,
}

/// Full meeting card: metadata, speakers, transcript, and latest job.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingDetail {
    pub meeting: MeetingView,
    pub speakers: Vec<SpeakerView>,
    pub segments: Vec<SegmentView>,
    pub job: Option<JobView>,
}

/// Configuration summary for the UI banner. No URLs, keys, or model paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub asr_configured: bool,
    pub diarizer_configured: bool,
    pub audio_retention_days: u32,
    pub app_version: String,
}
