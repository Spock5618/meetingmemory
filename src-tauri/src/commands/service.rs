//! Command services.
//!
//! Every function here is independent of the Tauri runtime and takes a
//! `Database`, an `AudioImporter`, or plain values. Tauri commands in `mod.rs`
//! only extract state and call these functions; tests call them directly with
//! in-memory SQLite and temporary directories.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::audio::AudioImporter;
use crate::db::Database;
use crate::db::codec::validate_meeting_id;
use crate::db::jobs::JobsRepo;
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{
    EmbeddingModel, IdentitySettings, Job, JobStatus, Meeting, MeetingSpeaker, MeetingStatus,
};
use crate::db::people::PeopleRepo;
use crate::db::segments::SegmentsRepo;
use crate::db::settings::SettingsRepo;
use crate::identity::manual;
use crate::queue;
use crate::retention::{self, RetentionSettings};

use super::dto::{
    CandidateView, ExcerptView, JobView, MeetingDetail, MeetingListItem, MeetingView,
    PersonMatchView, ProfileEligibility, RuntimeStatus, SegmentView, SpeakerView,
};
use super::error::{UiError, UiErrorCode};

/// List every meeting with its latest job, newest first.
pub fn list_meetings(db: &Database) -> Result<Vec<MeetingListItem>, UiError> {
    let items = db.with_conn(|conn| {
        let mut items = Vec::new();
        for meeting in MeetingsRepo::list(conn)? {
            let job = JobsRepo::latest_for_meeting(conn, &meeting.id)?;
            items.push(list_item(meeting, job));
        }
        Ok(items)
    })?;
    Ok(items)
}

/// Load the meeting card with speakers, transcript, and latest job.
pub fn meeting_detail(db: &Database, meeting_id: &str) -> Result<MeetingDetail, UiError> {
    ensure_valid_id(meeting_id)?;
    let detail = db.with_conn(|conn| build_meeting_detail(conn, meeting_id))?;
    detail.ok_or_else(|| UiError::new(UiErrorCode::MeetingNotFound))
}

/// Confirm an existing person for one speaker cluster.
pub fn assign_speaker(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    person_id: &str,
    now: &str,
) -> Result<MeetingDetail, UiError> {
    ensure_valid_id(meeting_id)?;
    manual::assign_existing_person(db, meeting_id, local_label, person_id, now)
        .map_err(UiError::from_identity)?;
    meeting_detail(db, meeting_id)
}

/// Create a new person for one speaker cluster.
pub fn create_speaker_person(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    name: Option<&str>,
    now: &str,
) -> Result<MeetingDetail, UiError> {
    ensure_valid_id(meeting_id)?;
    manual::create_person_for_cluster(db, meeting_id, local_label, name, now)
        .map_err(UiError::from_identity)?;
    meeting_detail(db, meeting_id)
}

/// Rename the person linked to one cluster without changing its status.
pub fn rename_speaker_person(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    name: &str,
    now: &str,
) -> Result<MeetingDetail, UiError> {
    ensure_valid_id(meeting_id)?;
    manual::rename_linked_person(db, meeting_id, local_label, name, now)
        .map_err(UiError::from_identity)?;
    meeting_detail(db, meeting_id)
}

/// Mark a `needs_review` cluster as unknown.
pub fn mark_speaker_unknown(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    now: &str,
) -> Result<MeetingDetail, UiError> {
    ensure_valid_id(meeting_id)?;
    manual::mark_unknown(db, meeting_id, local_label, now).map_err(UiError::from_identity)?;
    meeting_detail(db, meeting_id)
}

/// Search compatible people for manual assignment.
pub fn search_people(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    query: &str,
) -> Result<Vec<PersonMatchView>, UiError> {
    ensure_valid_id(meeting_id)?;
    let matches = manual::search_people_for_cluster(db, meeting_id, local_label, query, 20)
        .map_err(UiError::from_identity)?;
    let views = db.with_conn(|conn| {
        let mut views = Vec::new();
        for entry in matches {
            let person = PeopleRepo::get(conn, &entry.person_id)?;
            views.push(PersonMatchView {
                person_id: entry.person_id,
                name: person
                    .as_ref()
                    .and_then(|person| person.display_name.clone()),
                color: person.as_ref().and_then(|person| person.color.clone()),
                score: entry.score,
            });
        }
        Ok(views)
    })?;
    Ok(views)
}

fn build_meeting_detail(
    conn: &rusqlite::Connection,
    meeting_id: &str,
) -> crate::db::DbResult<Option<MeetingDetail>> {
    let Some(meeting) = MeetingsRepo::get(conn, meeting_id)? else {
        return Ok(None);
    };

    let settings = SettingsRepo::identity_settings(conn)?;
    let active_model = SettingsRepo::active_model(conn)?;

    let mut clusters = MeetingSpeakersRepo::list_by_meeting(conn, meeting_id)?;
    clusters.sort_by(|left, right| {
        first_turn_start(left)
            .cmp(&first_turn_start(right))
            .then_with(|| left.local_label.cmp(&right.local_label))
    });

    let mut speakers = Vec::new();
    let mut speaker_links: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    for cluster in clusters {
        let person = match cluster.person_id.as_deref() {
            Some(person_id) => PeopleRepo::get(conn, person_id)?,
            None => None,
        };
        let name = person
            .as_ref()
            .and_then(|person| person.display_name.clone());
        let color = person.as_ref().and_then(|person| person.color.clone());
        speaker_links.insert(
            cluster.local_label.clone(),
            (cluster.person_id.clone(), name.clone()),
        );

        let mut candidates = Vec::new();
        for candidate in &cluster.candidates {
            let candidate_person = PeopleRepo::get(conn, &candidate.person_id)?;
            candidates.push(CandidateView {
                person_id: candidate.person_id.clone(),
                name: candidate_person
                    .as_ref()
                    .and_then(|person| person.display_name.clone()),
                score: candidate.score,
            });
        }

        let excerpt = excerpt_for(&cluster);
        let profile_eligibility = profile_eligibility(&cluster, &settings, active_model.as_ref());

        speakers.push(SpeakerView {
            id: cluster.id,
            local_label: cluster.local_label,
            person_id: cluster.person_id,
            profile_id: cluster.profile_id,
            name,
            status: cluster.status,
            confidence: cluster.confidence,
            margin: cluster.margin,
            quality: cluster.quality,
            speech_ms: cluster.speech_ms,
            color,
            candidates,
            excerpt,
            profile_eligibility,
        });
    }

    let mut segments = Vec::new();
    for segment in SegmentsRepo::list_by_meeting(conn, meeting_id)? {
        let (speaker_id, speaker_name) = speaker_links
            .get(&segment.local_label)
            .cloned()
            .unwrap_or((None, None));
        segments.push(SegmentView {
            start_ms: segment.start_ms,
            end_ms: segment.end_ms,
            local_label: segment.local_label,
            speaker_id,
            speaker_name,
            text: segment.text,
        });
    }

    let job = JobsRepo::latest_for_meeting(conn, meeting_id)?;
    Ok(Some(MeetingDetail {
        meeting: meeting_view(meeting),
        speakers,
        segments,
        job: job.as_ref().map(job_view),
    }))
}

const EXCERPT_MAX_MS: i64 = 8_000;

fn first_turn_start(cluster: &MeetingSpeaker) -> i64 {
    cluster
        .turns
        .iter()
        .map(|turn| turn.start_ms)
        .min()
        .unwrap_or(i64::MAX)
}

fn excerpt_for(cluster: &MeetingSpeaker) -> Option<ExcerptView> {
    let turn = cluster.turns.iter().max_by(|left, right| {
        let left_len = left.end_ms - left.start_ms;
        let right_len = right.end_ms - right.start_ms;
        left_len
            .cmp(&right_len)
            .then_with(|| right.start_ms.cmp(&left.start_ms))
    })?;
    let length = turn.end_ms - turn.start_ms;
    if length <= EXCERPT_MAX_MS {
        return Some(ExcerptView {
            start_ms: turn.start_ms,
            end_ms: turn.end_ms,
        });
    }
    let start_ms = turn.start_ms + (length - EXCERPT_MAX_MS) / 2;
    Some(ExcerptView {
        start_ms,
        end_ms: start_ms + EXCERPT_MAX_MS,
    })
}

fn profile_eligibility(
    cluster: &MeetingSpeaker,
    settings: &IdentitySettings,
    active_model: Option<&EmbeddingModel>,
) -> ProfileEligibility {
    if let Some(model) = active_model
        && (model.model != cluster.model
            || model.version != cluster.model_version
            || model.dim != cluster.dim)
    {
        return ProfileEligibility::ModelMismatch;
    }
    if cluster.speech_ms < settings.min_speech_profile_ms {
        return ProfileEligibility::SpeechTooShort;
    }
    if cluster.quality < settings.quality_profile_min {
        return ProfileEligibility::QualityTooLow;
    }
    ProfileEligibility::Eligible
}

/// Normalize a source recording, create its meeting row, and return the list
/// item. The source file is never modified.
pub fn import_meeting(
    db: &Database,
    audio: &AudioImporter,
    source: &Path,
    now: &str,
) -> Result<MeetingListItem, UiError> {
    let meeting_id = format!("mtg_{}", uuid::Uuid::new_v4());
    let imported = audio.import(source, &meeting_id)?;

    let result = (|| -> Result<Meeting, UiError> {
        let retention = db.with_conn(|conn| RetentionSettings::load(conn))?;
        let audio_delete_after = retention::deadline_for(now, retention.audio_retention_days)?;
        let audio_path = imported
            .output_path
            .to_str()
            .ok_or_else(UiError::internal)?
            .to_string();
        let meeting = db.with_conn(|conn| {
            MeetingsRepo::create(
                conn,
                &NewMeeting {
                    id: meeting_id.clone(),
                    title: title_from_source(source),
                    started_at: now.to_string(),
                    duration_ms: imported.duration_ms,
                    status: MeetingStatus::Imported,
                    language: None,
                    asr_provider: None,
                    asr_model: None,
                    audio_path: Some(audio_path),
                    audio_delete_after,
                },
            )
        })?;
        Ok(meeting)
    })();

    match result {
        Ok(meeting) => Ok(list_item(meeting, None)),
        Err(error) => {
            // Best effort: never leave a normalized WAV behind a missing row.
            let _ = retention::remove_audio_file(&audio.audio_dir(), &meeting_id);
            Err(error)
        }
    }
}

/// Queue a meeting for processing. The caller is responsible for waking the
/// worker after a successful enqueue.
pub fn start_meeting(
    db: &Database,
    meeting_id: &str,
    now: &str,
    runtime: RuntimeStatus,
) -> Result<MeetingDetail, UiError> {
    ensure_valid_id(meeting_id)?;
    if !runtime.asr_configured {
        return Err(UiError::new(UiErrorCode::AsrNotConfigured));
    }
    if !runtime.diarizer_configured {
        return Err(UiError::new(UiErrorCode::DiarizerNotConfigured));
    }

    queue::enqueue(db, meeting_id, now)?;
    meeting_detail(db, meeting_id)
}

/// Cancel the active job of a meeting and return the refreshed card.
pub fn cancel_meeting(
    db: &Database,
    meeting_id: &str,
    now: &str,
) -> Result<MeetingDetail, UiError> {
    ensure_valid_id(meeting_id)?;
    let active = db.with_conn(|conn| JobsRepo::active_for_meeting(conn, meeting_id))?;
    let Some(job) = active else {
        return Err(UiError::new(UiErrorCode::JobNotCancellable));
    };
    queue::cancel(db, job.id, now)?;
    meeting_detail(db, meeting_id)
}

/// Absolute path of the normalized WAV, or `None` when it is unavailable.
///
/// The path is rebuilt from the validated meeting ID, never taken from
/// `meetings.audio_path`. Only regular files inside the app-data `audio/`
/// directory are returned.
pub fn audio_source(
    db: &Database,
    audio: &AudioImporter,
    meeting_id: &str,
) -> Result<Option<String>, UiError> {
    ensure_valid_id(meeting_id)?;

    let meeting = db.with_conn(|conn| MeetingsRepo::get(conn, meeting_id))?;
    let Some(meeting) = meeting else {
        return Ok(None);
    };
    if meeting.audio_path.is_none() {
        return Ok(None);
    }

    let audio_dir = audio.audio_dir();
    let path = audio_dir.join(format!("{meeting_id}.wav"));
    if path.parent() != Some(audio_dir.as_path()) {
        return Ok(None);
    }
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        _ => return Ok(None),
    }
    Ok(path.to_str().map(str::to_string))
}

/// Configuration summary shown in the UI banner.
pub fn runtime_status(
    db: &Database,
    asr_configured: bool,
    diarizer_configured: bool,
) -> Result<RuntimeStatus, UiError> {
    let retention = db.with_conn(|conn| RetentionSettings::load(conn))?;
    Ok(RuntimeStatus {
        asr_configured,
        diarizer_configured,
        audio_retention_days: retention.audio_retention_days,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

fn ensure_valid_id(meeting_id: &str) -> Result<(), UiError> {
    validate_meeting_id(meeting_id).map_err(|_| UiError::new(UiErrorCode::InvalidMeetingId))
}

fn list_item(meeting: Meeting, job: Option<Job>) -> MeetingListItem {
    MeetingListItem {
        audio_available: meeting.audio_path.is_some(),
        id: meeting.id,
        title: meeting.title,
        started_at: meeting.started_at,
        duration_ms: meeting.duration_ms,
        status: meeting.status,
        language: meeting.language,
        job: job.as_ref().map(job_view),
    }
}

fn meeting_view(meeting: Meeting) -> MeetingView {
    MeetingView {
        audio_available: meeting.audio_path.is_some(),
        id: meeting.id,
        title: meeting.title,
        started_at: meeting.started_at,
        duration_ms: meeting.duration_ms,
        status: meeting.status,
        language: meeting.language,
        asr_provider: meeting.asr_provider,
        asr_model: meeting.asr_model,
        audio_delete_after: meeting.audio_delete_after,
    }
}

fn job_view(job: &Job) -> JobView {
    JobView {
        status: job.status,
        progress: job.progress,
        attempts: job.attempts,
        error: job.error.clone(),
        next_retry_at: job.next_retry_at.clone(),
        active: job_active(job),
    }
}

fn job_active(job: &Job) -> bool {
    matches!(job.status, JobStatus::Pending | JobStatus::Running)
        || (job.status == JobStatus::Failed && job.next_retry_at.is_some())
}

/// Meeting title from the source file stem, cleaned and capped at 200 chars.
fn title_from_source(source: &Path) -> Option<String> {
    let stem = source.file_stem()?.to_string_lossy();
    let cleaned: String = stem
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    let truncated: String = trimmed.chars().take(200).collect();
    let truncated = truncated.trim();
    if truncated.is_empty() {
        None
    } else {
        Some(truncated.to_string())
    }
}
