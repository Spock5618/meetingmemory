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
use crate::db::models::{Job, JobStatus, Meeting, MeetingStatus};
use crate::db::people::PeopleRepo;
use crate::db::segments::SegmentsRepo;
use crate::queue;
use crate::retention::{self, RetentionSettings};

use super::dto::{
    JobView, MeetingDetail, MeetingListItem, MeetingView, RuntimeStatus, SegmentView, SpeakerView,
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

    let detail = db.with_conn(|conn| {
        let Some(meeting) = MeetingsRepo::get(conn, meeting_id)? else {
            return Err(crate::db::DbError::not_found("meeting", meeting_id));
        };

        let mut speakers = Vec::new();
        let mut speaker_links: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
        for cluster in MeetingSpeakersRepo::list_by_meeting(conn, meeting_id)? {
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
            speakers.push(SpeakerView {
                local_label: cluster.local_label,
                person_id: cluster.person_id,
                name,
                status: cluster.status,
                confidence: cluster.confidence,
                speech_ms: cluster.speech_ms,
                color,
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
        Ok(MeetingDetail {
            meeting: meeting_view(meeting),
            speakers,
            segments,
            job: job.as_ref().map(job_view),
        })
    });

    match detail {
        Ok(detail) => Ok(detail),
        Err(crate::db::DbError::NotFound {
            entity: "meeting", ..
        }) => Err(UiError::new(UiErrorCode::MeetingNotFound)),
        Err(error) => Err(UiError::from(error)),
    }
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
