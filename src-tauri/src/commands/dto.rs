//! Safe data-transfer objects for the WebView.
//!
//! These types deliberately expose only what the UI needs. Database paths,
//! embeddings, raw SQL, ASR endpoint configuration, and API keys never leave
//! Rust through this module. All JSON field names are `camelCase`.

use serde::{Deserialize, Serialize};

use crate::db::models::{JobStatus, MeetingStatus, ProfileStatus, SpeakerStatus};
use crate::retention::RetentionMode;
use crate::settings::{AsrMode, SettingsSource};
use crate::voices::VoiceExampleCategory;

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
    /// When the job was queued. The UI counts queue time from it.
    pub created_at: String,
    /// Start of the current pipeline stage; `None` for a pending job. The UI
    /// relies on the invariant that `updated_at` changes only on claim, stage
    /// entry, completion, error and cancel.
    pub updated_at: Option<String>,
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
    /// The person's directory name is hidden in this meeting; the UI shows the
    /// stable `spk_XXXX` from `person_id` instead.
    pub name_hidden: bool,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentStatusView {
    Ok,
    UnknownSpeaker,
    Unintelligible,
}

/// One speaker active in a transcript segment.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentSpeakerView {
    pub local_label: String,
    /// Best linked or suggested person. `null` only when neither exists.
    pub person_id: Option<String>,
    pub name: Option<String>,
    pub similarity: Option<f64>,
    /// The person is a review candidate, not an assigned identity.
    pub suggested: bool,
    /// Similarity is below `score_review`; the UI marks it as possibly wrong.
    pub below_threshold: bool,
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
    pub speakers: Vec<SegmentSpeakerView>,
    pub overlap: bool,
    pub status: SegmentStatusView,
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

/// A person who can lose or keep their voice profiles when a meeting is
/// deleted. Only the display name is exposed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletionPersonView {
    pub person_id: String,
    pub name: Option<String>,
}

/// What the delete-meeting dialog needs to know before asking about voice
/// embeddings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingDeletionInfo {
    /// Profiles of people who appear only in this meeting.
    pub profiles_deletable: i64,
    /// Profiles kept because their person appears in another meeting.
    pub profiles_kept_shared: i64,
    pub people_deletable: Vec<DeletionPersonView>,
    pub people_shared: Vec<DeletionPersonView>,
}

/// Result of resetting and re-queueing a meeting.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReprocessResult {
    pub job_id: i64,
    pub detail: MeetingDetail,
}

/// Summary shown after a meeting is deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteMeetingResult {
    pub profiles_deleted: i64,
    /// People soft-deleted because they spoke only in this meeting.
    pub people_deleted: i64,
    /// Profiles kept because the person appears in another meeting.
    pub profiles_kept_shared: i64,
    /// Profiles kept because the user declined to delete speakers.
    pub profiles_kept_by_choice: i64,
    pub audio_removed: bool,
}

/// Configuration summary for the UI banner. No URLs, keys, or model paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub asr_configured: bool,
    pub local_asr_configured: bool,
    pub asr_engine_available: bool,
    pub active_asr_model: Option<String>,
    pub diarizer_configured: bool,
    pub asr_mode: AsrMode,
    pub asr_consent_required: bool,
    pub active_embedding_model: Option<String>,
    pub models_ready: bool,
    pub migrating: bool,
    pub stale_profiles: i64,
    pub audio_retention_days: u32,
    pub onboarding_completed: bool,
    pub asr_error: Option<String>,
    pub diarizer_error: Option<String>,
    pub app_version: String,
}

/// Safe metadata for one downloadable Whisper model.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AsrModelOptionView {
    pub id: String,
    pub label: String,
    pub version: String,
    pub size_bytes: u64,
    pub license: String,
    pub languages: Vec<String>,
    pub ram_mb: u32,
    pub speed_rtf: f64,
    pub installed: bool,
    pub corrupt: bool,
    pub active: bool,
    pub downloadable: bool,
    pub bundled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AsrModelsView {
    pub engine_version: String,
    pub engine_available: bool,
    pub active: Option<String>,
    pub models: Vec<AsrModelOptionView>,
}

/// Location of the effective ASR configuration.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub onboarding_completed: bool,
    pub asr: AsrSettingsView,
    pub retention: RetentionSettingsView,
    pub export: ExportSettingsView,
    pub import_folder: ImportFolderSettingsView,
    pub identity: IdentitySettingsView,
    pub models: ModelsView,
    pub asr_models: AsrModelsView,
    pub diagnostics: DiagnosticsView,
}

/// Folder export settings shown in the settings screen.
///
/// `dir` is the folder explicitly chosen by the user via the dialog plugin.
/// Error codes never include paths; `dir_error` only names a stable code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSettingsView {
    pub dir: Option<String>,
    pub auto: bool,
    pub locale: String,
    pub ready_count: i64,
    pub dir_available: bool,
    pub dir_error: Option<String>,
}

/// Incoming-recordings folder settings shown in the settings screen.
///
/// `dir` is the folder explicitly chosen by the user via the dialog plugin.
/// Error codes never include paths; `dir_error` only names a stable code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFolderSettingsView {
    pub dir: Option<String>,
    pub dir_available: bool,
    pub dir_error: Option<String>,
    pub new_count: i64,
    pub extensions: Vec<String>,
}

/// One new recording waiting for a user decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportCandidateView {
    pub fingerprint: String,
    pub file_name: String,
    pub size_bytes: i64,
    pub modified_at: String,
}

/// Result of scanning the incoming-recordings folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchScanResult {
    pub candidates: Vec<ImportCandidateView>,
    pub new_count: i64,
    pub dir_available: bool,
    pub dir_error: Option<String>,
}

/// Outcome of a bulk export of all ready meetings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportAllResult {
    pub exported: i64,
    pub failed: i64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AsrSettingsView {
    pub provider: String,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub language: Option<String>,
    pub api_key_set: bool,
    pub source: SettingsSource,
    pub mode: AsrMode,
    pub consent_given: bool,
    pub consent_required: bool,
    /// Stable safe code, never a provider message.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelsView {
    pub active: Option<String>,
    pub segmentation: ModelOptionView,
    pub embedding: Vec<ModelOptionView>,
    pub diarizer_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOptionView {
    pub id: String,
    pub label: String,
    pub version: String,
    pub dim: i64,
    pub license: String,
    /// Public license link; never a download URL.
    pub license_url: String,
    pub installed: bool,
    pub compatible: bool,
    pub active: bool,
    pub size_bytes: u64,
    /// The model ships with the installer.
    pub bundled: bool,
    /// The user may download this model explicitly.
    pub downloadable: bool,
    /// Expected size from the runtime manifest; safe to show before download.
    pub download_size_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetentionSettingsView {
    pub mode: RetentionMode,
    pub days: u32,
    pub max_days: u32,
}

/// Identity thresholds in camelCase.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentitySettingsView {
    pub score_auto: f64,
    pub margin_auto: f64,
    pub score_review: f64,
    pub min_speech_auto_ms: i64,
    pub min_speech_profile_ms: i64,
    pub min_speech_match_ms: i64,
    pub quality_profile_min: f64,
    pub quality_auto_min: f64,
    pub max_profiles_per_person: i64,
    pub top_candidates: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsView {
    pub app_version: String,
    pub schema_version: u32,
    pub stale_profiles: i64,
    pub active_jobs: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelMigrationPreview {
    pub from: Option<String>,
    pub to: String,
    pub stale: i64,
    pub reembeddable: i64,
    pub without_audio: i64,
    pub active_jobs: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelMigrationReport {
    pub from: Option<String>,
    pub to: String,
    pub stale: i64,
    pub reembedded: i64,
    pub archived: i64,
    pub skipped: i64,
    pub failed: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetentionPreview {
    pub days: u32,
    pub affected: u32,
    pub expired: u32,
    pub skipped_busy: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupView {
    pub due: u32,
    pub deleted: u32,
    pub missing: u32,
    pub skipped: u32,
    pub failed: u32,
    pub orphans_removed: u32,
    pub partials_removed: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetentionApplyReport {
    pub days: u32,
    pub updated: u32,
    pub expired: u32,
    pub skipped_busy: u32,
    pub cleanup: CleanupView,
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
    /// Up to three playable segments of this cluster, longest first.
    pub clips: Vec<ClipView>,
}

/// A transcript segment the person card can play. `text` is `None` when the
/// cluster has no transcribed segments and the fallback turn is used.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipView {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: Option<String>,
}

/// One meeting where the person spoke.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonMeetingView {
    pub meeting_id: String,
    pub title: Option<String>,
    pub started_at: String,
    /// The person's name is hidden in this meeting.
    pub name_hidden: bool,
    /// The meeting still references an audio file (existence is checked when
    /// the user presses play).
    pub audio_available: bool,
    pub clusters: Vec<PersonClusterView>,
}

/// Full person card.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonDetail {
    pub person: PersonView,
    pub profiles: Vec<VoiceProfileView>,
    pub meetings: Vec<PersonMeetingView>,
    /// Meetings where the name is currently hidden.
    pub hidden_meetings: i64,
}

/// One stored clean voice example. No paths and no embeddings.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceExampleView {
    pub id: String,
    pub category: VoiceExampleCategory,
    /// Cluster purity (`quality`) used as the weight shown in the card.
    pub quality: f64,
    pub duration_ms: i64,
    pub source_meeting_id: String,
    pub source_meeting_title: Option<String>,
    pub source_meeting_started_at: Option<String>,
    pub source_profile_id: Option<String>,
    pub created_at: String,
    /// The WAV is still present and can be played.
    pub audio_available: bool,
}

/// Up to three clean voice examples of a person, one per quality category.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceExamplesView {
    pub person_id: String,
    /// The presumed person: directory name or stable `spk_XXXX`.
    pub name: Option<String>,
    pub examples: Vec<VoiceExampleView>,
}

/// Write-only input for the metadata-only model-list probe.
///
/// `api_key` is never persisted: it is used for this request only and falls
/// back to the stored keychain or environment value when omitted.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AsrProbeInput {
    pub base_url: String,
    #[serde(default)]
    pub api_key: Option<String>,
}

/// How a directory name applies to meetings that already exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameScopeInput {
    All,
    Future,
}

/// Editable input from the people form.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonUpdateInput {
    pub name: Option<String>,
    pub aliases: Vec<String>,
    pub notes: Option<String>,
    pub color: Option<String>,
    /// Omitted when only aliases, notes or color change.
    #[serde(default)]
    pub name_scope: Option<NameScopeInput>,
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
