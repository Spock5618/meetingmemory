use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::error::{DbError, DbResult};

macro_rules! string_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $($variant:ident => $value:literal),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $value),+
                }
            }
        }

        impl TryFrom<&str> for $name {
            type Error = DbError;

            fn try_from(value: &str) -> DbResult<Self> {
                match value {
                    $($value => Ok(Self::$variant),)+
                    other => Err(DbError::invalid(format!(
                        "unknown {} value: {other}",
                        stringify!($name)
                    ))),
                }
            }
        }
    };
}

string_enum! {
    /// Lifecycle of an imported meeting.
    pub enum MeetingStatus {
        Imported => "imported",
        Processing => "processing",
        Ready => "ready",
        Failed => "failed",
    }
}

string_enum! {
    /// State of a voice profile in the registry.
    pub enum ProfileStatus {
        Active => "active",
        Stale => "stale",
        Rejected => "rejected",
    }
}

string_enum! {
    /// State of a meeting-local speaker cluster.
    pub enum SpeakerStatus {
        Auto => "auto",
        Confirmed => "confirmed",
        New => "new",
        NeedsReview => "needs_review",
        Unknown => "unknown",
        Rejected => "rejected",
        Superseded => "superseded",
    }
}

string_enum! {
    /// Who owns a speaker link decision.
    pub enum LinkSource {
        Auto => "auto",
        User => "user",
    }
}

string_enum! {
    /// Append-only history actions from docs/core-identity.md.
    pub enum HistoryAction {
        Match => "match",
        Unmatch => "unmatch",
        MergeClusters => "merge_clusters",
        SplitCluster => "split_cluster",
        NewPerson => "new_person",
        Rename => "rename",
        MergePeople => "merge_people",
        ProfileCreate => "profile_create",
        ProfileReject => "profile_reject",
        ProfileStale => "profile_stale",
        ModelMigration => "model_migration",
        PersonDelete => "person_delete",
    }
}

string_enum! {
    /// Actor that produced a history event.
    pub enum HistoryActor {
        Auto => "auto",
        User => "user",
        Migration => "migration",
        System => "system",
    }
}

string_enum! {
    /// Queue state of a background job.
    pub enum JobStatus {
        Pending => "pending",
        Running => "running",
        Done => "done",
        Failed => "failed",
        Cancelled => "cancelled",
    }
}

/// A person in the local registry. The global ID is `spk_XXXX`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub display_name: Option<String>,
    pub aliases: Vec<String>,
    pub notes: Option<String>,
    pub color: Option<String>,
    pub created_at: String,
    pub merged_into: Option<String>,
    pub deleted_at: Option<String>,
}

/// A voice fingerprint belonging to one person. The ID is `vp_XXXX`.
///
/// `Debug` redacts the embedding: it is biometric data and must not leak into
/// logs through incidental formatting.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceProfile {
    pub id: String,
    pub person_id: String,
    pub embedding: Vec<f32>,
    pub dim: i64,
    pub model: String,
    pub model_version: String,
    pub source_meeting_id: Option<String>,
    pub speech_ms: i64,
    pub samples: i64,
    pub quality: f64,
    pub status: ProfileStatus,
    pub created_at: String,
    pub rejected_at: Option<String>,
}

impl std::fmt::Debug for VoiceProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceProfile")
            .field("id", &self.id)
            .field("person_id", &self.person_id)
            .field("embedding", &format_args!("[redacted; dim={}]", self.dim))
            .field("dim", &self.dim)
            .field("model", &self.model)
            .field("model_version", &self.model_version)
            .field("source_meeting_id", &self.source_meeting_id)
            .field("speech_ms", &self.speech_ms)
            .field("samples", &self.samples)
            .field("quality", &self.quality)
            .field("status", &self.status)
            .field("created_at", &self.created_at)
            .field("rejected_at", &self.rejected_at)
            .finish()
    }
}

/// A diarization cluster inside one meeting. The ID is `ms_XXXX`.
///
/// `Debug` redacts the embedding for the same reason as `VoiceProfile`.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct MeetingSpeaker {
    pub id: String,
    pub meeting_id: String,
    pub local_label: String,
    pub turns: Vec<TimeRange>,
    /// Ranges where short-window embeddings say only this cluster's voice is
    /// present. Empty for meetings processed before UX-003; consumers then fall
    /// back to streamed turns.
    #[serde(default)]
    pub exclusive_turns: Vec<TimeRange>,
    /// Ranges where this cluster is the best or second-best match for a short
    /// window. Used to attribute words and to detect overlap.
    #[serde(default)]
    pub active_turns: Vec<TimeRange>,
    pub speech_ms: i64,
    pub samples: i64,
    pub embedding: Vec<f32>,
    pub dim: i64,
    pub model: String,
    pub model_version: String,
    pub quality: f64,
    pub profile_id: Option<String>,
    pub person_id: Option<String>,
    pub confidence: Option<f64>,
    pub runner_up: Option<f64>,
    pub margin: Option<f64>,
    pub candidates: Vec<Candidate>,
    pub status: SpeakerStatus,
    pub link_source: Option<LinkSource>,
    pub superseded_by: Vec<String>,
    pub created_at: String,
    pub updated_at: Option<String>,
}

impl std::fmt::Debug for MeetingSpeaker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeetingSpeaker")
            .field("id", &self.id)
            .field("meeting_id", &self.meeting_id)
            .field("local_label", &self.local_label)
            .field("turns", &self.turns)
            .field("exclusive_turns", &self.exclusive_turns)
            .field("active_turns", &self.active_turns)
            .field("speech_ms", &self.speech_ms)
            .field("samples", &self.samples)
            .field("embedding", &format_args!("[redacted; dim={}]", self.dim))
            .field("dim", &self.dim)
            .field("model", &self.model)
            .field("model_version", &self.model_version)
            .field("quality", &self.quality)
            .field("profile_id", &self.profile_id)
            .field("person_id", &self.person_id)
            .field("confidence", &self.confidence)
            .field("runner_up", &self.runner_up)
            .field("margin", &self.margin)
            .field("candidates", &self.candidates)
            .field("status", &self.status)
            .field("link_source", &self.link_source)
            .field("superseded_by", &self.superseded_by)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

/// An imported recording with its metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meeting {
    pub id: String,
    pub title: Option<String>,
    pub started_at: String,
    pub duration_ms: i64,
    pub status: MeetingStatus,
    pub language: Option<String>,
    pub asr_provider: Option<String>,
    pub asr_model: Option<String>,
    pub audio_path: Option<String>,
    pub audio_delete_after: Option<String>,
    pub diarization_model: Option<String>,
    pub diarization_version: Option<String>,
}

/// A timed transcript segment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub id: i64,
    pub meeting_id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub local_label: String,
    pub text: String,
    pub words: Vec<Word>,
    /// Active speakers of the segment. For segments with words this mirrors
    /// the union of word attribution; for provider segments without words it
    /// is the only attribution. Empty on pre-UX-003 rows.
    #[serde(default)]
    pub speakers: Vec<WordSpeaker>,
}

/// One speaker attributed to a timed unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordSpeaker {
    pub local_label: String,
    /// Cosine similarity with the matched voice profile. `None` when the
    /// cluster has no scored profile (e.g. a new person).
    #[serde(default)]
    pub similarity: Option<f64>,
}

/// A single timestamped word from an ASR response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
    #[serde(default)]
    pub confidence: Option<f64>,
    /// Additive attribution from UX-003. Old rows decode to an empty list.
    #[serde(default)]
    pub speakers: Vec<WordSpeaker>,
}

/// A background processing job. The queue loop is implemented later.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub id: i64,
    pub meeting_id: Option<String>,
    pub job_type: String,
    pub status: JobStatus,
    pub progress: f64,
    pub error: Option<String>,
    pub attempts: i64,
    pub next_retry_at: Option<String>,
    pub created_at: String,
    pub updated_at: Option<String>,
}

/// One immutable row of the speaker-link audit log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeakerLinkEvent {
    pub id: i64,
    pub at: String,
    pub action: HistoryAction,
    pub actor: HistoryActor,
    pub meeting_speaker_id: Option<String>,
    pub person_id: Option<String>,
    pub payload: Value,
}

/// Input for appending a history row. The ID is assigned by SQLite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeakerLinkEventDraft {
    pub at: String,
    pub action: HistoryAction,
    pub actor: HistoryActor,
    pub meeting_speaker_id: Option<String>,
    pub person_id: Option<String>,
    pub payload: Value,
}

/// Embedding model identity. Embeddings are only comparable within a triple.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddingModel {
    pub model: String,
    pub version: String,
    pub dim: i64,
}

/// A candidate person for `needs_review`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub person_id: String,
    pub profile_id: String,
    pub score: f64,
}

/// A half-open time interval in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeRange {
    pub start_ms: i64,
    pub end_ms: i64,
}

/// Identity thresholds stored in `settings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IdentitySettings {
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

impl Default for IdentitySettings {
    fn default() -> Self {
        Self {
            score_auto: 0.80,
            margin_auto: 0.10,
            score_review: 0.70,
            min_speech_auto_ms: 120_000,
            min_speech_profile_ms: 10_000,
            min_speech_match_ms: 10_000,
            quality_profile_min: 0.55,
            quality_auto_min: 0.60,
            max_profiles_per_person: 8,
            top_candidates: 3,
        }
    }
}

impl IdentitySettings {
    /// Validate the cross-field constraints from docs/speaker-identity.md §4.
    pub fn validate(&self) -> DbResult<()> {
        let unit = |value: f64| (0.0..=1.0).contains(&value);
        if !unit(self.score_auto) || !unit(self.score_review) || !unit(self.margin_auto) {
            return Err(DbError::invalid(
                "identity scores must be between 0.0 and 1.0",
            ));
        }
        if self.score_review <= 0.0 || self.score_review >= self.score_auto {
            return Err(DbError::invalid(
                "identity settings require 0 < score_review < score_auto",
            ));
        }
        if !unit(self.quality_profile_min) || !unit(self.quality_auto_min) {
            return Err(DbError::invalid(
                "identity quality thresholds must be between 0.0 and 1.0",
            ));
        }
        if self.quality_profile_min > self.quality_auto_min {
            return Err(DbError::invalid(
                "identity settings require quality_profile_min <= quality_auto_min",
            ));
        }
        if self.min_speech_match_ms < 0
            || self.min_speech_match_ms > self.min_speech_profile_ms
            || self.min_speech_profile_ms > self.min_speech_auto_ms
        {
            return Err(DbError::invalid(
                "identity settings require 0 <= min_speech_match_ms <= min_speech_profile_ms <= min_speech_auto_ms",
            ));
        }
        if !(1..=32).contains(&self.max_profiles_per_person) {
            return Err(DbError::invalid(
                "max_profiles_per_person must be between 1 and 32",
            ));
        }
        if !(1..=10).contains(&self.top_candidates) {
            return Err(DbError::invalid("top_candidates must be between 1 and 10"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_are_valid() {
        let settings = IdentitySettings::default();
        settings.validate().expect("defaults must be valid");
        assert!((settings.score_auto - 0.80).abs() < f64::EPSILON);
        assert_eq!(settings.top_candidates, 3);
    }

    #[test]
    fn invalid_settings_are_rejected() {
        let defaults = IdentitySettings::default();

        let settings = IdentitySettings {
            score_review: defaults.score_auto,
            ..defaults.clone()
        };
        assert!(settings.validate().is_err());

        let settings = IdentitySettings {
            min_speech_profile_ms: defaults.min_speech_match_ms - 1,
            ..defaults.clone()
        };
        assert!(settings.validate().is_err());

        let settings = IdentitySettings {
            max_profiles_per_person: 0,
            ..defaults
        };
        assert!(settings.validate().is_err());
    }

    #[test]
    fn enum_round_trip() {
        for status in [
            SpeakerStatus::Auto,
            SpeakerStatus::Confirmed,
            SpeakerStatus::New,
            SpeakerStatus::NeedsReview,
            SpeakerStatus::Unknown,
            SpeakerStatus::Rejected,
            SpeakerStatus::Superseded,
        ] {
            assert_eq!(SpeakerStatus::try_from(status.as_str()).unwrap(), status);
        }
        assert!(ProfileStatus::try_from("missing").is_err());
    }
}
