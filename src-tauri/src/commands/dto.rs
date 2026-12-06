//! Safe data-transfer objects for the WebView.
//!
//! These types deliberately expose only what the UI needs. Database paths,
//! embeddings, raw SQL, ASR endpoint configuration, and API keys never leave
//! Rust through this module. All JSON field names are `camelCase`.

use serde::{Deserialize, Serialize};

use crate::db::models::{JobStatus, MeetingStatus, ProfileStatus, SpeakerStatus};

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

/// One diarization turn of a speaker cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnView {
    pub start_ms: i64,
    pub end_ms: i64,
}

/// A time range sent by the split dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeRangeInput {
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
    pub turns: Vec<TurnView>,
    pub profile_eligibility: ProfileEligibility,
    pub profile_add: ProfileAddStatus,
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

/// Result of merging or splitting clusters: the refreshed card and the new
/// labels the UI can highlight.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterEditResult {
    pub detail: MeetingDetail,
    pub local_labels: Vec<String>,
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

/// One row of the people directory.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonListItem {
    pub id: String,
    pub name: Option<String>,
    pub aliases: Vec<String>,
    pub color: Option<String>,
    pub active_profiles: i64,
    pub total_profiles: i64,
    pub meetings: i64,
}

/// Editable person fields shown in the card header.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonView {
    pub id: String,
    pub name: Option<String>,
    pub aliases: Vec<String>,
    pub notes: Option<String>,
    pub color: Option<String>,
    pub created_at: String,
}

/// A voice profile without its embedding.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceProfileView {
    pub id: String,
    pub model: String,
    pub model_version: String,
    pub speech_ms: i64,
    pub samples: i64,
    pub quality: f64,
    pub status: ProfileStatus,
    pub source_meeting_id: Option<String>,
    pub source_meeting_title: Option<String>,
    pub created_at: String,
}

/// One cluster inside a person appearance.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonClusterView {
    pub local_label: String,
    pub status: SpeakerStatus,
    pub speech_ms: i64,
    pub confidence: Option<f64>,
}

/// One meeting where the person spoke.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonMeetingView {
    pub meeting_id: String,
    pub title: Option<String>,
    pub started_at: String,
    pub clusters: Vec<PersonClusterView>,
}

/// Full person card.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonDetail {
    pub person: PersonView,
    pub profiles: Vec<VoiceProfileView>,
    pub meetings: Vec<PersonMeetingView>,
}

/// Editable input from the people form.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonUpdateInput {
    pub name: Option<String>,
    pub aliases: Vec<String>,
    pub notes: Option<String>,
    pub color: Option<String>,
}

/// Result of merging two people.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePeopleResult {
    pub person: PersonDetail,
    pub adopted_name: Option<String>,
    pub moved_profiles: i64,
    pub moved_clusters: i64,
    pub rejected_profiles: Vec<String>,
}

/// Whether a linked cluster can record an additional voice profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileAddStatus {
    Available,
    Recorded,
    NotLinked,
    SimilarityHigh,
    SpeechTooShort,
    QualityTooLow,
    ModelMismatch,
}

/// Result of recording a profile from a cluster.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddSpeakerProfileResult {
    pub detail: MeetingDetail,
    pub profile_id: String,
    pub active: bool,
    pub archived_profile_id: Option<String>,
}

/// Result of exporting one meeting. Only file names, never absolute paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub json_file: String,
    pub markdown_file: String,
}
