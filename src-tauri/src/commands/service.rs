//! Command services.
//!
//! Every function here is independent of the Tauri runtime and takes a
//! `Database`, an `AudioImporter`, or plain values. Tauri commands in `mod.rs`
//! only extract state and call these functions; tests call them directly with
//! in-memory SQLite and temporary directories.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use crate::audio::AudioImporter;
use crate::db::Database;
use crate::db::codec::validate_meeting_id;
use crate::db::history::HistoryRepo;
use crate::db::jobs::JobsRepo;
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{
    EmbeddingModel, IdentitySettings, Job, JobStatus, Meeting, MeetingSpeaker, MeetingStatus,
    ProfileStatus, VoiceProfile,
};
use crate::db::people::PeopleRepo;
use crate::db::segments::SegmentsRepo;
use crate::db::settings::SettingsRepo;
use crate::diarize::{DiarizeError, Diarizer};
use crate::export::{self, ExportLocale};
use crate::identity::clusters;
use crate::identity::manual;
use crate::identity::math::cosine;
use crate::identity::people::{self as people_directory, PersonUpdate};
use crate::queue;
use crate::retention::{self, RetentionSettings};

use super::dto::{
    AddSpeakerProfileResult, CandidateView, ClusterEditResult, ExcerptView, ExportResult, JobView,
    MeetingDetail, MeetingListItem, MeetingView, MergePeopleResult, PersonClusterView,
    PersonDetail, PersonListItem, PersonMatchView, PersonMeetingView, PersonUpdateInput,
    PersonView, ProfileAddStatus, ProfileEligibility, RuntimeStatus, SegmentView, SpeakerView,
    TimeRangeInput, TurnView, VoiceProfileView,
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

/// Merge two or more clusters of one meeting and return the refreshed card.
pub fn merge_speakers(
    db: &Database,
    meeting_id: &str,
    local_labels: &[String],
    now: &str,
) -> Result<ClusterEditResult, UiError> {
    ensure_valid_id(meeting_id)?;
    let outcome = clusters::merge_clusters(db, meeting_id, local_labels, now)
        .map_err(UiError::from_identity)?;
    let detail = meeting_detail(db, meeting_id)?;
    Ok(ClusterEditResult {
        detail,
        local_labels: vec![outcome.target_label],
    })
}

/// Split one cluster into ranges, recomputing embeddings from the normalized
/// WAV. This is the only cluster edit that needs audio and the diarizer.
pub fn split_speaker(
    db: &Database,
    audio: &AudioImporter,
    diarizer: Option<&Diarizer>,
    meeting_id: &str,
    local_label: &str,
    ranges: &[TimeRangeInput],
    now: &str,
) -> Result<ClusterEditResult, UiError> {
    ensure_valid_id(meeting_id)?;
    let time_ranges: Vec<crate::db::models::TimeRange> = ranges
        .iter()
        .map(|range| crate::db::models::TimeRange {
            start_ms: range.start_ms,
            end_ms: range.end_ms,
        })
        .collect();
    let plan = clusters::prepare_split(db, meeting_id, local_label, &time_ranges)
        .map_err(UiError::from_identity)?;

    let meeting = db
        .with_conn(|conn| MeetingsRepo::get(conn, meeting_id))?
        .ok_or_else(|| UiError::new(UiErrorCode::MeetingNotFound))?;
    if meeting.audio_path.is_none() {
        return Err(UiError::new(UiErrorCode::SplitAudioUnavailable));
    }

    let audio_dir = audio.audio_dir();
    let path = audio_dir.join(format!("{meeting_id}.wav"));
    if path.parent() != Some(audio_dir.as_path()) {
        return Err(UiError::new(UiErrorCode::SplitAudioUnavailable));
    }
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        _ => return Err(UiError::new(UiErrorCode::SplitAudioUnavailable)),
    }

    let diarizer = diarizer.ok_or_else(|| UiError::new(UiErrorCode::DiarizerNotConfigured))?;
    let config = diarizer.config();
    if config.embedding_model_id != plan.source_model
        || config.model_version != plan.source_model_version
    {
        return Err(UiError::new(UiErrorCode::ModelMismatch));
    }

    let embeddings = diarizer
        .embed_ranges(&path, &plan.ranges)
        .map_err(|error| match error {
            DiarizeError::FileNotFound
            | DiarizeError::FileNotFile
            | DiarizeError::FileEmpty
            | DiarizeError::Io(_) => UiError::new(UiErrorCode::SplitAudioUnavailable),
            DiarizeError::ModelMismatch(_) => UiError::new(UiErrorCode::ModelMismatch),
            _ => UiError::new(UiErrorCode::SplitFailed),
        })?;

    let outcome =
        clusters::apply_split(db, &plan, &embeddings, now).map_err(UiError::from_identity)?;
    let detail = meeting_detail(db, meeting_id)?;
    Ok(ClusterEditResult {
        detail,
        local_labels: outcome.new_labels,
    })
}

/// Detach a cluster from its person and profile without touching either.
pub fn unmatch_speaker(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    now: &str,
) -> Result<MeetingDetail, UiError> {
    ensure_valid_id(meeting_id)?;
    clusters::unmatch_cluster(db, meeting_id, local_label, now).map_err(UiError::from_identity)?;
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

/// Directory list with case-insensitive name/alias search.
pub fn list_people(db: &Database, query: &str) -> Result<Vec<PersonListItem>, UiError> {
    let summaries =
        people_directory::search_people(db, query, 200).map_err(UiError::from_identity)?;
    Ok(summaries
        .into_iter()
        .map(|summary| PersonListItem {
            id: summary.id,
            name: summary.display_name,
            aliases: summary.aliases,
            color: summary.color,
            active_profiles: summary.active_profiles,
            total_profiles: summary.total_profiles,
            meetings: summary.meetings,
        })
        .collect())
}

/// Load a person card with profiles and meeting appearances.
pub fn get_person(db: &Database, person_id: &str) -> Result<PersonDetail, UiError> {
    let data = people_directory::get_person(db, person_id).map_err(UiError::from_identity)?;
    db.with_conn(|conn| build_person_detail(conn, data))
        .map_err(UiError::from)
}

/// Update the editable person fields and return the refreshed card.
pub fn update_person(
    db: &Database,
    person_id: &str,
    input: PersonUpdateInput,
    now: &str,
) -> Result<PersonDetail, UiError> {
    let update = PersonUpdate {
        display_name: input.name,
        aliases: input.aliases,
        notes: input.notes,
        color: input.color,
    };
    people_directory::update_person(db, person_id, &update, now).map_err(UiError::from_identity)?;
    get_person(db, person_id)
}

/// Merge the source person into the target and return the target card.
pub fn merge_people(
    db: &Database,
    source_person_id: &str,
    target_person_id: &str,
    now: &str,
) -> Result<MergePeopleResult, UiError> {
    let summary = people_directory::merge_people(db, source_person_id, target_person_id, now)
        .map_err(UiError::from_identity)?;
    let person = get_person(db, target_person_id)?;
    Ok(MergePeopleResult {
        person,
        adopted_name: summary.adopted_name,
        moved_profiles: i64::try_from(summary.moved_profiles).unwrap_or(i64::MAX),
        moved_clusters: i64::try_from(summary.moved_clusters).unwrap_or(i64::MAX),
        rejected_profiles: summary.rejected_profiles,
    })
}

/// Delete a person: profiles are removed and clusters are depersonalized.
pub fn delete_person(db: &Database, person_id: &str, now: &str) -> Result<(), UiError> {
    people_directory::delete_person(db, person_id, now)
        .map(|_| ())
        .map_err(UiError::from_identity)
}

/// Record the linked cluster as an additional profile and return the card.
pub fn add_speaker_profile(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    now: &str,
) -> Result<AddSpeakerProfileResult, UiError> {
    ensure_valid_id(meeting_id)?;
    let outcome = people_directory::add_profile_for_cluster(db, meeting_id, local_label, now)
        .map_err(UiError::from_identity)?;
    let detail = meeting_detail(db, meeting_id)?;
    Ok(AddSpeakerProfileResult {
        detail,
        profile_id: outcome.profile_id,
        active: outcome.active,
        archived_profile_id: outcome.archived_profile_id,
    })
}

fn build_person_detail(
    conn: &rusqlite::Connection,
    data: people_directory::PersonDetailData,
) -> crate::db::DbResult<PersonDetail> {
    let people_directory::PersonDetailData {
        person,
        profiles,
        appearances,
    } = data;

    let mut profile_views = Vec::with_capacity(profiles.len());
    for profile in profiles {
        let source_meeting_title = match profile.source_meeting_id.as_deref() {
            Some(meeting_id) => {
                MeetingsRepo::get(conn, meeting_id)?.and_then(|meeting| meeting.title)
            }
            None => None,
        };
        profile_views.push(VoiceProfileView {
            id: profile.id,
            model: profile.model,
            model_version: profile.model_version,
            speech_ms: profile.speech_ms,
            samples: profile.samples,
            quality: profile.quality,
            status: profile.status,
            source_meeting_id: profile.source_meeting_id,
            source_meeting_title,
            created_at: profile.created_at,
        });
    }

    let meetings = appearances
        .into_iter()
        .map(|appearance| PersonMeetingView {
            meeting_id: appearance.meeting.id,
            title: appearance.meeting.title,
            started_at: appearance.meeting.started_at,
            clusters: appearance
                .clusters
                .into_iter()
                .map(|cluster| PersonClusterView {
                    local_label: cluster.local_label,
                    status: cluster.status,
                    speech_ms: cluster.speech_ms,
                    confidence: cluster.confidence,
                })
                .collect(),
        })
        .collect();

    Ok(PersonDetail {
        person: PersonView {
            id: person.id,
            name: person.display_name,
            aliases: person.aliases,
            notes: person.notes,
            color: person.color,
            created_at: person.created_at,
        },
        profiles: profile_views,
        meetings,
    })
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
    let all_profiles = crate::db::profiles::VoiceProfilesRepo::list_all(conn)?;
    let profile_created = HistoryRepo::profile_created_speaker_ids(conn, meeting_id)?;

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
        let profile_add = profile_add_status(
            &cluster,
            &settings,
            active_model.as_ref(),
            &all_profiles,
            &profile_created,
        );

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
            turns: cluster
                .turns
                .iter()
                .map(|turn| TurnView {
                    start_ms: turn.start_ms,
                    end_ms: turn.end_ms,
                })
                .collect(),
            profile_eligibility,
            profile_add,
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

fn profile_add_status(
    cluster: &MeetingSpeaker,
    settings: &IdentitySettings,
    active_model: Option<&EmbeddingModel>,
    profiles: &[VoiceProfile],
    profile_created: &BTreeSet<String>,
) -> ProfileAddStatus {
    let linked = matches!(
        cluster.status,
        crate::db::models::SpeakerStatus::Auto
            | crate::db::models::SpeakerStatus::Confirmed
            | crate::db::models::SpeakerStatus::New
    );
    if !linked || cluster.person_id.is_none() {
        return ProfileAddStatus::NotLinked;
    }
    if profile_created.contains(&cluster.id) {
        return ProfileAddStatus::Recorded;
    }
    let model_matches = active_model.is_some_and(|model| {
        model.model == cluster.model
            && model.version == cluster.model_version
            && model.dim == cluster.dim
    });
    if !model_matches {
        return ProfileAddStatus::ModelMismatch;
    }
    if cluster.speech_ms < settings.min_speech_profile_ms {
        return ProfileAddStatus::SpeechTooShort;
    }
    if cluster.quality < settings.quality_profile_min || !has_positive_norm(&cluster.embedding) {
        return ProfileAddStatus::QualityTooLow;
    }

    let person_id = cluster.person_id.as_deref().unwrap_or_default();
    let mut best = 0.0_f64;
    for profile in profiles.iter().filter(|profile| {
        profile.status == ProfileStatus::Active
            && profile.person_id == person_id
            && profile.model == cluster.model
            && profile.model_version == cluster.model_version
            && profile.dim == cluster.dim
    }) {
        if let Ok(score) = cosine(&cluster.embedding, &profile.embedding) {
            best = best.max(score.clamp(0.0, 1.0));
        }
    }
    if best >= settings.score_auto {
        ProfileAddStatus::SimilarityHigh
    } else {
        ProfileAddStatus::Available
    }
}

fn has_positive_norm(embedding: &[f32]) -> bool {
    embedding
        .iter()
        .map(|value| {
            let value = f64::from(*value);
            value * value
        })
        .sum::<f64>()
        > 0.0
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

/// Export one ready meeting as `transcript.json` and `transcript.md`.
///
/// The directory comes from the dialog plugin. The export is read-only and
/// returns only file names, never absolute paths.
pub fn export_meeting(
    db: &Database,
    meeting_id: &str,
    directory: &Path,
    locale: &str,
    now: &str,
) -> Result<ExportResult, UiError> {
    ensure_valid_id(meeting_id)?;
    let transcript = export::build_export(db, meeting_id, now)?;
    let files = export::write_export(
        directory,
        meeting_id,
        &transcript,
        ExportLocale::parse(locale),
    )?;
    Ok(ExportResult {
        json_file: files.json_file,
        markdown_file: files.markdown_file,
    })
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
