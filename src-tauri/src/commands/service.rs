//! Command services.
//!
//! Every function here is independent of the Tauri runtime and takes a
//! `Database`, an `AudioImporter`, or plain values. Tauri commands in `mod.rs`
//! only extract state and call these functions; tests call them directly with
//! in-memory SQLite and temporary directories.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use crate::AppPaths;
use crate::align::{SpeakerAttribution, persist_alignment, reattribute_segments};
use crate::asr::{AsrProbe, catalog as asr_catalog, from_clients, local as local_asr};
use crate::audio::AudioImporter;
use crate::db::codec::validate_meeting_id;
use crate::db::history::HistoryRepo;
use crate::db::jobs::JobsRepo;
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{
    EmbeddingModel, HistoryAction, HistoryActor, IdentitySettings, Job, JobStatus, Meeting,
    MeetingSpeaker, MeetingStatus, ProfileStatus, SpeakerLinkEventDraft, VoiceProfile,
};
use crate::db::name_visibility::NameVisibilityRepo;
use crate::db::people::PeopleRepo;
use crate::db::profiles::VoiceProfilesRepo;
use crate::db::segments::SegmentsRepo;
use crate::db::settings::{ExportSettings, SettingsRepo};
use crate::db::watched_files::{WatchedFileInput, WatchedFilesRepo, WatchedStatus};
use crate::db::{Database, DbResult};
use crate::diarize::{AttributionTarget, DiarizeError, Diarizer, Turn};
use crate::export::{self, AutoExportFailure, ExportLocale};
use crate::identity::clusters;
use crate::identity::manual;
use crate::identity::math::cosine;
use crate::identity::migration;
use crate::identity::people::{self as people_directory, NameScope, PersonUpdate};
use crate::queue;
use crate::retention::{self, RetentionSettings};
use crate::runtime::Runtime;
use crate::settings::{
    self, AppSettings, AsrMode, AsrSettingsInput, EnvSettings, ExportSettingsInput,
    IdentitySettingsInput, SecretStore, models as model_catalog,
};
use crate::voices;
use crate::watch;

use super::dto::{
    AddSpeakerProfileResult, AsrModelOptionView, AsrModelsView, AsrProbeInput, AsrSettingsView,
    CandidateView, CleanupView, ClipView, ClusterEditResult, DeleteMeetingResult,
    DeletionPersonView, DiagnosticsView, ExcerptView, ExportAllResult, ExportResult,
    ExportSettingsView, IdentitySettingsView, ImportCandidateView, ImportFolderSettingsView,
    JobView, MeetingDeletionInfo, MeetingDetail, MeetingListItem, MeetingView, MergePeopleResult,
    ModelMigrationPreview, ModelMigrationReport, ModelOptionView, ModelsView, PersonClusterView,
    PersonDetail, PersonListItem, PersonMatchView, PersonMeetingView, PersonUpdateInput,
    PersonView, ProfileAddStatus, ProfileEligibility, ReprocessResult, RetentionApplyReport,
    RetentionPreview, RetentionSettingsView, RuntimeStatus, SegmentSpeakerView, SegmentStatusView,
    SegmentView, SettingsView, SpeakerView, TimeRangeInput, TurnView, VoiceExampleView,
    VoiceExamplesView, VoiceProfileView, WatchScanResult,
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
/// Lazily recompute short-window attribution for a meeting processed before
/// UX-003. Stored centroids and turns are reused; only short windows are
/// embedded. Best-effort: a missing diarizer or audio leaves the meeting as is.
pub fn ensure_attribution(
    db: &Database,
    audio: &AudioImporter,
    diarizer: Option<&Diarizer>,
    meeting_id: &str,
    now: &str,
) -> Result<bool, UiError> {
    ensure_valid_id(meeting_id)?;
    let meeting = db.with_conn(|conn| MeetingsRepo::get(conn, meeting_id))?;
    let Some(meeting) = meeting else {
        return Ok(false);
    };
    if meeting.status != MeetingStatus::Ready {
        return Ok(false);
    }

    let reconciled = crate::identity::reconcile_unknown_clusters(db, meeting_id, now)? != 0;

    let clusters = db.with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, meeting_id))?;
    let live: Vec<MeetingSpeaker> = clusters
        .into_iter()
        .filter(|cluster| cluster.status != crate::db::models::SpeakerStatus::Superseded)
        .collect();
    let needs_backfill = live.iter().any(|cluster| {
        cluster.active_turns.is_empty()
            && cluster.local_label != crate::diarize::UNKNOWN_LABEL
            && !cluster.embedding.is_empty()
    });
    if !needs_backfill {
        return Ok(reconciled);
    }
    let Some(diarizer) = diarizer else {
        return Ok(reconciled);
    };

    let audio_dir = audio.audio_dir();
    let path = audio_dir.join(format!("{meeting_id}.wav"));
    if path.parent() != Some(audio_dir.as_path()) {
        return Ok(false);
    }
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        _ => return Ok(reconciled),
    }

    let targets: Vec<AttributionTarget> = live
        .iter()
        .filter(|cluster| {
            cluster.local_label != crate::diarize::UNKNOWN_LABEL && !cluster.embedding.is_empty()
        })
        .map(|cluster| AttributionTarget {
            local_label: cluster.local_label.clone(),
            turns: cluster.turns.clone(),
            embedding: cluster.embedding.clone(),
            dim: usize::try_from(cluster.dim).unwrap_or(0),
        })
        .collect();
    let ranges = match diarizer.attribute_ranges(&path, &targets) {
        Ok(ranges) => ranges,
        Err(error) => {
            eprintln!("speaker attribution backfill skipped: {error}");
            return Ok(false);
        }
    };
    let by_label: HashMap<&str, &crate::diarize::AttributionRanges> = ranges
        .iter()
        .map(|ranges| (ranges.local_label.as_str(), ranges))
        .collect();
    db.with_conn(|conn| {
        for cluster in &live {
            if let Some(ranges) = by_label.get(cluster.local_label.as_str()) {
                MeetingSpeakersRepo::update_attribution_in(
                    conn,
                    &cluster.id,
                    &ranges.exclusive_turns,
                    &ranges.active_turns,
                )?;
            }
        }
        Ok(())
    })?;

    // Rebuild transcript attribution from existing words without touching ASR.
    let clusters = db.with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, meeting_id))?;
    let live: Vec<MeetingSpeaker> = clusters
        .into_iter()
        .filter(|cluster| cluster.status != crate::db::models::SpeakerStatus::Superseded)
        .collect();
    let mut turns = Vec::new();
    let mut attribution = Vec::new();
    for cluster in &live {
        for range in &cluster.turns {
            turns.push(Turn {
                start_ms: range.start_ms,
                end_ms: range.end_ms,
                local_label: cluster.local_label.clone(),
            });
        }
        attribution.push(SpeakerAttribution {
            local_label: cluster.local_label.clone(),
            similarity: cluster.confidence,
            active_turns: if cluster.active_turns.is_empty() {
                cluster.turns.clone()
            } else {
                cluster.active_turns.clone()
            },
        });
    }
    turns.sort_by(|left, right| {
        left.start_ms
            .cmp(&right.start_ms)
            .then_with(|| left.end_ms.cmp(&right.end_ms))
            .then_with(|| left.local_label.cmp(&right.local_label))
    });
    if !turns.is_empty() {
        let segments = db.with_conn(|conn| SegmentsRepo::list_by_meeting(conn, meeting_id))?;
        if !segments.is_empty() {
            let alignment = reattribute_segments(&segments, &turns, &attribution)?;
            persist_alignment(db, meeting_id, &alignment)?;
        }
    }

    if let Err(error) = voices::create_for_meeting(db, audio.app_data_dir(), meeting_id, now, &path)
    {
        eprintln!("voice examples skipped: {}", error.code());
    }
    Ok(true)
}

/// Run [`ensure_attribution`] for every meeting where a person has a cluster.
pub fn ensure_person_attribution(
    db: &Database,
    audio: &AudioImporter,
    diarizer: Option<&Diarizer>,
    person_id: &str,
    now: &str,
) -> Result<usize, UiError> {
    let clusters =
        db.with_conn(|conn| MeetingSpeakersRepo::list_by_person(conn, person_id, false))?;
    let mut meetings = BTreeSet::new();
    for cluster in clusters {
        meetings.insert(cluster.meeting_id);
    }
    let mut changed = 0;
    for meeting_id in meetings {
        if ensure_attribution(db, audio, diarizer, &meeting_id, now)? {
            changed += 1;
        }
    }
    Ok(changed)
}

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
    audio: &AudioImporter,
    meeting_id: &str,
    local_labels: &[String],
    now: &str,
) -> Result<ClusterEditResult, UiError> {
    ensure_valid_id(meeting_id)?;
    let outcome = clusters::merge_clusters(db, meeting_id, local_labels, now)
        .map_err(UiError::from_identity)?;
    prune_voice_examples(db, audio, meeting_id);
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
    prune_voice_examples(db, audio, meeting_id);
    let detail = meeting_detail(db, meeting_id)?;
    Ok(ClusterEditResult {
        detail,
        local_labels: outcome.new_labels,
    })
}

/// Detach a cluster from its person and profile without touching either.
pub fn unmatch_speaker(
    db: &Database,
    audio: &AudioImporter,
    meeting_id: &str,
    local_label: &str,
    now: &str,
) -> Result<MeetingDetail, UiError> {
    ensure_valid_id(meeting_id)?;
    clusters::unmatch_cluster(db, meeting_id, local_label, now).map_err(UiError::from_identity)?;
    prune_voice_examples(db, audio, meeting_id);
    meeting_detail(db, meeting_id)
}

/// Best-effort removal of examples tied to superseded or relinked clusters.
fn prune_voice_examples(db: &Database, audio: &AudioImporter, meeting_id: &str) {
    if let Err(error) = voices::prune_meeting_clusters(db, audio.app_data_dir(), meeting_id) {
        eprintln!("voice examples prune skipped: {}", error.code());
    }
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

/// Stored voice examples of a person, without lazy creation.
pub fn list_voice_examples(
    db: &Database,
    audio: &AudioImporter,
    person_id: &str,
) -> Result<VoiceExamplesView, UiError> {
    build_voice_examples(db, audio.app_data_dir(), person_id)
}

/// Fill missing quality categories from meetings whose audio still exists.
pub fn ensure_voice_examples(
    db: &Database,
    audio: &AudioImporter,
    person_id: &str,
    now: &str,
) -> Result<VoiceExamplesView, UiError> {
    voices::ensure_for_person(db, audio.app_data_dir(), person_id, now).map_err(voice_error)?;
    build_voice_examples(db, audio.app_data_dir(), person_id)
}

/// Safe path of one example WAV for `convertFileSrc`.
pub fn voice_example_source(
    audio: &AudioImporter,
    person_id: &str,
    example_id: &str,
) -> Result<Option<String>, UiError> {
    let path =
        voices::example_source(audio.app_data_dir(), person_id, example_id).map_err(voice_error)?;
    Ok(path.and_then(|path| path.to_str().map(str::to_string)))
}

fn build_voice_examples(
    db: &Database,
    voices_dir: &Path,
    person_id: &str,
) -> Result<VoiceExamplesView, UiError> {
    voices::validate_person_id(person_id).map_err(voice_error)?;
    let manifest = voices::load_manifest(voices_dir, person_id).unwrap_or_default();
    let person = db
        .with_conn(|conn| PeopleRepo::get(conn, person_id))?
        .ok_or_else(|| UiError::new(UiErrorCode::PersonNotFound))?;

    let mut examples = Vec::with_capacity(manifest.examples.len());
    for example in manifest.examples {
        let audio_available = matches!(
            voices::example_path(voices_dir, person_id, &example),
            Ok(Some(_))
        );
        let meeting = db.with_conn(|conn| MeetingsRepo::get(conn, &example.source_meeting_id))?;
        let (title, started_at) = meeting
            .map(|meeting| (meeting.title, meeting.started_at))
            .unwrap_or((None, String::new()));
        examples.push(VoiceExampleView {
            id: example.id,
            category: example.category,
            quality: example.quality,
            duration_ms: example.duration_ms,
            source_meeting_id: example.source_meeting_id,
            source_meeting_title: title,
            source_meeting_started_at: (!started_at.is_empty()).then_some(started_at),
            source_profile_id: example.source_profile_id,
            created_at: example.created_at,
            audio_available,
        });
    }

    Ok(VoiceExamplesView {
        person_id: person_id.to_string(),
        name: person.display_name,
        examples,
    })
}

fn voice_error(error: voices::VoiceExamplesError) -> UiError {
    match error {
        voices::VoiceExamplesError::InvalidPersonId
        | voices::VoiceExamplesError::ExampleNotFound => UiError::new(UiErrorCode::PersonNotFound),
        voices::VoiceExamplesError::Db(_) => UiError::new(UiErrorCode::DatabaseError),
        _ => UiError::new(UiErrorCode::InternalError),
    }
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
        name_scope: input.name_scope.map(|scope| match scope {
            super::dto::NameScopeInput::All => NameScope::All,
            super::dto::NameScopeInput::Future => NameScope::Future,
        }),
    };
    people_directory::update_person(db, person_id, &update, now).map_err(UiError::from_identity)?;
    get_person(db, person_id)
}

/// Merge the source person into the target and return the target card.
pub fn merge_people(
    db: &Database,
    audio: &AudioImporter,
    source_person_id: &str,
    target_person_id: &str,
    now: &str,
) -> Result<MergePeopleResult, UiError> {
    let summary = people_directory::merge_people(db, source_person_id, target_person_id, now)
        .map_err(UiError::from_identity)?;
    if let Err(error) =
        voices::merge_people_dirs(audio.app_data_dir(), source_person_id, target_person_id)
    {
        eprintln!("voice examples merge skipped: {}", error.code());
    }
    let person = get_person(db, target_person_id)?;
    Ok(MergePeopleResult {
        person,
        adopted_name: summary.adopted_name,
        moved_profiles: i64::try_from(summary.moved_profiles).unwrap_or(i64::MAX),
        moved_clusters: i64::try_from(summary.moved_clusters).unwrap_or(i64::MAX),
        rejected_profiles: summary.rejected_profiles,
    })
}

/// Delete a person: profiles are removed, clusters are depersonalized and the
/// person's voice-example directory is deleted.
pub fn delete_person(
    db: &Database,
    audio: &AudioImporter,
    person_id: &str,
    now: &str,
) -> Result<(), UiError> {
    people_directory::delete_person(db, person_id, now).map_err(UiError::from_identity)?;
    if let Err(error) = voices::remove_person_dir(audio.app_data_dir(), person_id) {
        eprintln!("voice examples delete skipped: {}", error.code());
    }
    Ok(())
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
    let person_id = person.id.clone();
    let hidden_meetings = NameVisibilityRepo::count(conn, &person_id)?;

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

    let mut meetings = Vec::with_capacity(appearances.len());
    for appearance in appearances {
        let name_hidden = NameVisibilityRepo::is_hidden(conn, &appearance.meeting.id, &person_id)?;
        let audio_available = appearance.meeting.audio_path.is_some();
        let segments = SegmentsRepo::list_by_meeting(conn, &appearance.meeting.id)?;
        let all_clusters = MeetingSpeakersRepo::list_by_meeting(conn, &appearance.meeting.id)?;
        let clusters = appearance
            .clusters
            .into_iter()
            .map(|cluster| PersonClusterView {
                local_label: cluster.local_label.clone(),
                status: cluster.status,
                speech_ms: cluster.speech_ms,
                confidence: cluster.confidence,
                clips: clips_for_cluster(&segments, &cluster, &all_clusters),
            })
            .collect();
        meetings.push(PersonMeetingView {
            meeting_id: appearance.meeting.id,
            title: appearance.meeting.title,
            started_at: appearance.meeting.started_at,
            name_hidden,
            audio_available,
            clusters,
        });
    }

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
        hidden_meetings,
    })
}

const CLIP_MAX_MS: i64 = 8_000;
const CLIPS_PER_CLUSTER: usize = 3;

/// Up to three playable segments of a cluster, longest text first. Segments
/// that overlap a turn of another live cluster are skipped: a fragment with two
/// voices is worse than no fragment. When the cluster has no transcribed
/// segments, its longest turn is returned without text so the user can still
/// listen.
fn clips_for_cluster(
    segments: &[crate::db::models::Segment],
    cluster: &MeetingSpeaker,
    all_clusters: &[MeetingSpeaker],
) -> Vec<ClipView> {
    let mut candidates: Vec<&crate::db::models::Segment> = segments
        .iter()
        .filter(|segment| {
            segment.local_label == cluster.local_label
                && !segment.text.trim().is_empty()
                && (cluster.exclusive_turns.is_empty()
                    || inside_exclusive(cluster, segment.start_ms, segment.end_ms))
                && (cluster.exclusive_turns.is_empty() || segment.speakers.len() <= 1)
                && !overlaps_other_cluster(
                    segment.start_ms,
                    segment.end_ms,
                    &cluster.local_label,
                    all_clusters,
                )
        })
        .collect();
    candidates.sort_by(|left, right| {
        right
            .text
            .chars()
            .count()
            .cmp(&left.text.chars().count())
            .then_with(|| left.start_ms.cmp(&right.start_ms))
    });

    let mut clips = Vec::new();
    let mut ranges = BTreeSet::new();
    for segment in candidates {
        if clips.len() >= CLIPS_PER_CLUSTER {
            break;
        }
        let start_ms = segment.start_ms;
        let end_ms = segment.end_ms.min(start_ms + CLIP_MAX_MS);
        if !ranges.insert((start_ms, end_ms)) {
            continue;
        }
        clips.push(ClipView {
            start_ms,
            end_ms,
            text: Some(segment.text.clone()),
        });
    }

    if clips.is_empty() {
        let turn = if cluster.exclusive_turns.is_empty() {
            cluster
                .turns
                .iter()
                .filter(|turn| {
                    !overlaps_other_cluster(
                        turn.start_ms,
                        turn.end_ms,
                        &cluster.local_label,
                        all_clusters,
                    )
                })
                .max_by(|left, right| {
                    let left_len = left.end_ms - left.start_ms;
                    let right_len = right.end_ms - right.start_ms;
                    left_len
                        .cmp(&right_len)
                        .then_with(|| right.start_ms.cmp(&left.start_ms))
                })
        } else {
            cluster.exclusive_turns.iter().max_by(|left, right| {
                let left_len = left.end_ms - left.start_ms;
                let right_len = right.end_ms - right.start_ms;
                left_len
                    .cmp(&right_len)
                    .then_with(|| right.start_ms.cmp(&left.start_ms))
            })
        };
        if let Some(turn) = turn {
            clips.push(ClipView {
                start_ms: turn.start_ms,
                end_ms: turn.end_ms.min(turn.start_ms + CLIP_MAX_MS),
                text: None,
            });
        }
    }

    clips.sort_by_key(|clip| clip.start_ms);
    clips
}

/// Whether a range lies entirely inside one short-window exclusive range.
fn inside_exclusive(cluster: &MeetingSpeaker, start_ms: i64, end_ms: i64) -> bool {
    cluster
        .exclusive_turns
        .iter()
        .any(|range| range.start_ms <= start_ms && end_ms <= range.end_ms)
}

/// Whether a range of one cluster intersects any turn of another live cluster.
/// Superseded rows are history and must not block playback.
fn overlaps_other_cluster(
    start_ms: i64,
    end_ms: i64,
    local_label: &str,
    all_clusters: &[MeetingSpeaker],
) -> bool {
    all_clusters.iter().any(|other| {
        other.local_label != local_label
            && other.status != crate::db::models::SpeakerStatus::Superseded
            && other
                .turns
                .iter()
                .any(|turn| turn.start_ms < end_ms && start_ms < turn.end_ms)
    })
}

/// Cosine similarity with the cluster's voice profile.
///
/// Auto clusters already store it. New/confirmed clusters often have no
/// stored confidence because their profile was created from this very cluster;
/// fall back to the profile vector, and use the cluster quality when the
/// profile was built from the same meeting (mean cosine of its source windows).
fn effective_similarity(cluster: &MeetingSpeaker, profiles: &[VoiceProfile]) -> Option<f64> {
    if let Some(value) = cluster.confidence
        && (0.0..=1.0).contains(&value)
    {
        return Some(value);
    }
    let profile_id = cluster.profile_id.as_deref()?;
    let profile = profiles.iter().find(|profile| {
        profile.id == profile_id
            && profile.model == cluster.model
            && profile.model_version == cluster.model_version
            && profile.dim == cluster.dim
    })?;
    if profile.source_meeting_id.as_deref() == Some(cluster.meeting_id.as_str()) {
        return (0.0..=1.0)
            .contains(&cluster.quality)
            .then_some(cluster.quality);
    }
    cosine(&cluster.embedding, &profile.embedding)
        .ok()
        .filter(|value| (0.0..=1.0).contains(value))
}

/// Resolved link of one cluster for transcript attribution.
struct ResolvedSpeakerLink {
    person_id: Option<String>,
    name: Option<String>,
    similarity: Option<f64>,
    linked: bool,
    suggested: bool,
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
    let mut speaker_links: HashMap<String, ResolvedSpeakerLink> = HashMap::new();
    let hidden_people = NameVisibilityRepo::hidden_person_ids_for_meeting(conn, meeting_id)?;
    for cluster in clusters {
        let person = match cluster.person_id.as_deref() {
            Some(person_id) => PeopleRepo::get(conn, person_id)?,
            None => None,
        };
        let name = person
            .as_ref()
            .and_then(|person| person.display_name.clone());
        let name_hidden = cluster
            .person_id
            .as_deref()
            .is_some_and(|person_id| hidden_people.contains(person_id));
        let color = person.as_ref().and_then(|person| person.color.clone());
        let linked = matches!(
            cluster.status,
            crate::db::models::SpeakerStatus::Auto
                | crate::db::models::SpeakerStatus::Confirmed
                | crate::db::models::SpeakerStatus::New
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

        let suggestion = if linked { None } else { candidates.first() };
        speaker_links.insert(
            cluster.local_label.clone(),
            ResolvedSpeakerLink {
                person_id: if linked {
                    cluster.person_id.clone()
                } else {
                    suggestion.map(|candidate| candidate.person_id.clone())
                },
                name: if linked {
                    if name_hidden { None } else { name.clone() }
                } else {
                    suggestion.and_then(|candidate| candidate.name.clone())
                },
                similarity: effective_similarity(&cluster, &all_profiles),
                linked,
                suggested: suggestion.is_some(),
            },
        );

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
            name_hidden,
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
        let source = if segment.speakers.is_empty() {
            let confidence = speaker_links
                .get(&segment.local_label)
                .and_then(|link| link.similarity);
            vec![(segment.local_label.clone(), confidence)]
        } else {
            segment
                .speakers
                .iter()
                .map(|speaker| (speaker.local_label.clone(), speaker.similarity))
                .collect()
        };

        let mut attributed = Vec::with_capacity(source.len());
        let mut linked_count = 0;
        let mut first_named: Option<(Option<String>, Option<String>)> = None;
        for (local_label, similarity) in &source {
            let link = speaker_links.get(local_label);
            let similarity = (*similarity).or_else(|| link.and_then(|link| link.similarity));
            let suggested = link.is_some_and(|link| link.suggested);
            let below_threshold = similarity.is_some_and(|score| score < settings.score_review);
            let person_id = link.and_then(|link| link.person_id.clone());
            let name = link.and_then(|link| link.name.clone());
            if link.is_some_and(|link| link.linked) {
                linked_count += 1;
            }
            if first_named.is_none() && person_id.is_some() {
                first_named = Some((person_id.clone(), name.clone()));
            }
            attributed.push(SegmentSpeakerView {
                local_label: local_label.clone(),
                person_id,
                name,
                similarity,
                suggested,
                below_threshold,
            });
        }
        attributed.dedup_by(|left, right| {
            left.person_id.is_some()
                && left.person_id == right.person_id
                && left.similarity == right.similarity
        });

        let status = if segment.text.trim().is_empty() {
            SegmentStatusView::Unintelligible
        } else if linked_count == 0 {
            SegmentStatusView::UnknownSpeaker
        } else {
            SegmentStatusView::Ok
        };
        let (speaker_id, speaker_name) = first_named.unwrap_or((None, None));
        segments.push(SegmentView {
            start_ms: segment.start_ms,
            end_ms: segment.end_ms,
            local_label: segment.local_label,
            speaker_id,
            speaker_name,
            text: segment.text,
            overlap: source.len() > 1,
            speakers: attributed,
            status,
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
    let source = if cluster.exclusive_turns.is_empty() {
        &cluster.turns
    } else {
        &cluster.exclusive_turns
    };
    let turn = source.iter().max_by(|left, right| {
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
        let audio_delete_after =
            retention::deadline_for(now, retention.mode, retention.audio_retention_days)?;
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
    ensure_runtime_ready(&runtime)?;

    queue::enqueue(db, meeting_id, now)?;
    meeting_detail(db, meeting_id)
}

/// Check that the configured ASR and diarizer can run a pipeline.
fn ensure_runtime_ready(runtime: &RuntimeStatus) -> Result<(), UiError> {
    if !runtime.asr_configured {
        return Err(match runtime.asr_error.as_deref() {
            Some("asr_model_missing") => UiError::new(UiErrorCode::AsrModelMissing),
            Some("asr_model_corrupt") => UiError::new(UiErrorCode::AsrModelCorrupt),
            Some("asr_engine_missing") => UiError::new(UiErrorCode::AsrEngineMissing),
            _ => UiError::new(UiErrorCode::AsrNotConfigured),
        });
    }
    if !runtime.diarizer_configured {
        return Err(UiError::new(UiErrorCode::DiarizerNotConfigured));
    }
    if runtime.asr_consent_required {
        return Err(UiError::new(UiErrorCode::AsrConsentRequired));
    }
    if runtime.migrating {
        return Err(UiError::new(UiErrorCode::MeetingBusy));
    }
    Ok(())
}

/// Error when the pipeline lock is held by another meeting or a migration.
fn pipeline_busy(runtime: &Runtime) -> UiError {
    if runtime.is_migrating() {
        UiError::new(UiErrorCode::MeetingBusy)
    } else {
        UiError::new(UiErrorCode::JobInProgress)
    }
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

/// Reset a meeting's transcript, speaker clusters and jobs, then queue it
/// again with the current ASR, diarization and identity settings.
///
/// People and voice profiles are intentionally left alone: deleting them is a
/// separate decision in [`delete_meeting`].
pub fn reprocess_meeting(
    db: &Database,
    audio: &AudioImporter,
    runtime: &Runtime,
    meeting_id: &str,
    now: &str,
    status: RuntimeStatus,
) -> Result<ReprocessResult, UiError> {
    ensure_valid_id(meeting_id)?;
    let meeting = db.with_conn(|conn| MeetingsRepo::get(conn, meeting_id))?;
    if meeting.is_none() {
        return Err(UiError::new(UiErrorCode::MeetingNotFound));
    }
    if audio_source(db, audio, meeting_id)?.is_none() {
        return Err(UiError::new(UiErrorCode::MeetingAudioMissing));
    }
    ensure_runtime_ready(&status)?;
    let retention_settings = db.with_conn(|conn| RetentionSettings::load(conn))?;
    let audio_delete_after = retention::deadline_for(
        now,
        retention_settings.mode,
        retention_settings.audio_retention_days,
    )?;

    let result = runtime
        .try_with_pipeline_write(|| {
            queue::reprocess(db, meeting_id, now, audio_delete_after.as_deref()).map_err(|error| {
                match error {
                    queue::QueueError::JobAlreadyActive(_) => {
                        UiError::new(UiErrorCode::JobInProgress)
                    }
                    other => UiError::from_queue(other),
                }
            })
        })
        .ok_or_else(|| pipeline_busy(runtime))?;
    let job = result?;
    let detail = meeting_detail(db, meeting_id)?;
    Ok(ReprocessResult {
        job_id: job.id,
        detail,
    })
}

/// Voice profiles the delete dialog may offer to remove.
///
/// Only people who appear exclusively in this meeting are eligible. A person
/// linked to another meeting, or holding a profile sourced from another
/// meeting, keeps every profile.
pub fn meeting_deletion_info(
    db: &Database,
    meeting_id: &str,
) -> Result<MeetingDeletionInfo, UiError> {
    ensure_valid_id(meeting_id)?;
    let meeting = db.with_conn(|conn| MeetingsRepo::get(conn, meeting_id))?;
    if meeting.is_none() {
        return Err(UiError::new(UiErrorCode::MeetingNotFound));
    }
    let plan = db.with_conn(|conn| deletion_plan(conn, meeting_id))?;
    Ok(MeetingDeletionInfo {
        profiles_deletable: plan.profiles_deletable,
        profiles_kept_shared: plan.profiles_kept_shared,
        people_deletable: plan.people_deletable,
        people_shared: plan.people_shared,
    })
}

/// Delete a meeting and, optionally, the voice profiles of speakers who
/// appear only in this meeting.
///
/// The audio file is removed after the database transaction commits. A failed
/// file removal never blocks the deletion: the orphan scan in retention will
/// pick the WAV up later.
///
/// `speaker_link_history` is append-only by schema, so its audit rows stay
/// even after the meeting disappears.
pub fn delete_meeting(
    db: &Database,
    audio: &AudioImporter,
    runtime: &Runtime,
    meeting_id: &str,
    delete_speakers: bool,
    now: &str,
) -> Result<DeleteMeetingResult, UiError> {
    ensure_valid_id(meeting_id)?;
    if runtime.is_migrating() {
        return Err(UiError::new(UiErrorCode::MeetingBusy));
    }

    let result = runtime
        .try_with_pipeline_write(|| -> Result<(DeleteMeetingResult, Vec<String>), UiError> {
            let meeting = db.with_conn(|conn| MeetingsRepo::get(conn, meeting_id))?;
            if meeting.is_none() {
                return Err(UiError::new(UiErrorCode::MeetingNotFound));
            }
            let active = db.with_conn(|conn| JobsRepo::active_for_meeting(conn, meeting_id))?;
            if active.is_some() {
                return Err(UiError::new(UiErrorCode::JobInProgress));
            }

            let (summary, deleted_people) = db.with_conn(|conn| {
                let tx = conn.transaction()?;
                let plan = deletion_plan(&tx, meeting_id)?;
                MeetingSpeakersRepo::delete_by_meeting(&tx, meeting_id)?;
                SegmentsRepo::delete_by_meeting(&tx, meeting_id)?;
                JobsRepo::delete_by_meeting(&tx, meeting_id)?;
                let mut deleted_people = Vec::new();
                let (profiles_deleted, people_deleted) = if delete_speakers {
                    let profiles_deleted = VoiceProfilesRepo::delete_many(&tx, &plan.profile_ids)?;
                    for person in &plan.people_deletable {
                        PeopleRepo::soft_delete(&tx, &person.person_id, now)?;
                        NameVisibilityRepo::delete_by_person(&tx, &person.person_id)?;
                        deleted_people.push(person.person_id.clone());
                        HistoryRepo::append(
                            &tx,
                            &SpeakerLinkEventDraft {
                                at: now.to_string(),
                                action: HistoryAction::PersonDelete,
                                actor: HistoryActor::User,
                                meeting_speaker_id: None,
                                person_id: Some(person.person_id.clone()),
                                payload: json!({ "source": "meeting_delete" }),
                            },
                        )?;
                    }
                    (
                        i64::try_from(profiles_deleted).unwrap_or(i64::MAX),
                        i64::try_from(plan.people_deletable.len()).unwrap_or(i64::MAX),
                    )
                } else {
                    (0, 0)
                };
                let profiles_kept_by_choice = if delete_speakers {
                    0
                } else {
                    plan.profiles_deletable
                };
                MeetingsRepo::delete(&tx, meeting_id)?;
                tx.commit()?;
                Ok((
                    DeleteMeetingResult {
                        profiles_deleted,
                        people_deleted,
                        profiles_kept_shared: plan.profiles_kept_shared,
                        profiles_kept_by_choice,
                        audio_removed: false,
                    },
                    deleted_people,
                ))
            })?;
            Ok((summary, deleted_people))
        })
        .ok_or_else(|| pipeline_busy(runtime))?;
    let (summary, deleted_people) = result?;

    // Examples belong to the deleted people, not to the meeting: only a
    // deleted person takes their examples with them.
    for person_id in deleted_people {
        if let Err(error) = voices::remove_person_dir(audio.app_data_dir(), &person_id) {
            eprintln!("voice examples delete skipped: {}", error.code());
        }
    }

    let audio_removed = matches!(
        retention::remove_audio_file(&audio.audio_dir(), meeting_id),
        Ok(retention::Removal::Deleted)
    );
    Ok(DeleteMeetingResult {
        audio_removed,
        ..summary
    })
}

#[derive(Debug, Default)]
struct DeletionPlan {
    profile_ids: Vec<String>,
    profiles_deletable: i64,
    profiles_kept_shared: i64,
    people_deletable: Vec<DeletionPersonView>,
    people_shared: Vec<DeletionPersonView>,
}

fn deletion_plan(conn: &rusqlite::Connection, meeting_id: &str) -> DbResult<DeletionPlan> {
    let mut person_ids: BTreeSet<String> = BTreeSet::new();
    person_ids.extend(MeetingSpeakersRepo::distinct_person_ids(conn, meeting_id)?);
    person_ids.extend(VoiceProfilesRepo::distinct_person_ids_by_source(
        conn, meeting_id,
    )?);

    let mut plan = DeletionPlan::default();
    for person_id in person_ids {
        let profiles = VoiceProfilesRepo::list_by_person(conn, &person_id)?;
        let name = PeopleRepo::get(conn, &person_id)?.and_then(|person| person.display_name);
        let mut referenced_elsewhere = false;
        for profile in &profiles {
            if MeetingSpeakersRepo::profile_referenced_outside_meeting(
                conn,
                &profile.id,
                meeting_id,
            )? {
                referenced_elsewhere = true;
                break;
            }
        }
        let shared = MeetingSpeakersRepo::appears_in_other_meeting(conn, &person_id, meeting_id)?
            || VoiceProfilesRepo::has_source_outside_meeting(conn, &person_id, meeting_id)?
            || referenced_elsewhere;
        let view = DeletionPersonView { person_id, name };
        if shared {
            plan.profiles_kept_shared += i64::try_from(profiles.len()).unwrap_or(i64::MAX);
            plan.people_shared.push(view);
        } else {
            plan.profiles_deletable += i64::try_from(profiles.len()).unwrap_or(i64::MAX);
            plan.profile_ids
                .extend(profiles.into_iter().map(|profile| profile.id));
            plan.people_deletable.push(view);
        }
    }
    Ok(plan)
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

fn validate_export_locale(locale: &str) -> Result<&str, UiError> {
    match locale {
        "ru" | "en" => Ok(locale),
        _ => Err(UiError::new(UiErrorCode::InvalidExportSettings)),
    }
}

/// Validate and persist folder export preferences.
pub fn save_export_settings(db: &Database, input: ExportSettingsInput) -> Result<(), UiError> {
    let locale = validate_export_locale(&input.locale)?.to_string();
    let directory = match input.dir {
        Some(raw) if !raw.trim().is_empty() => {
            let canonical = export::validate_writable_directory(Path::new(raw.trim()))
                .map_err(UiError::from_auto_export)?;
            Some(canonical.to_string_lossy().into_owned())
        }
        _ => None,
    };
    let auto = input.auto && directory.is_some();
    let settings = ExportSettings {
        directory,
        auto,
        locale,
    };
    db.with_conn(|conn| SettingsRepo::set_export_settings(conn, &settings))?;
    Ok(())
}

/// Export every ready meeting into the chosen folder; counts and a safe code
/// are returned instead of failing the whole batch.
pub fn export_all_ready(
    db: &Database,
    directory: &str,
    locale: &str,
    now: &str,
) -> Result<ExportAllResult, UiError> {
    let locale = ExportLocale::parse(validate_export_locale(locale)?);
    let ready_ids = db.with_conn(|conn| MeetingsRepo::list_ready_ids(conn))?;
    let directory = Path::new(directory);
    if let Err(error) = export::resolve_directory(directory) {
        return Ok(ExportAllResult {
            exported: 0,
            failed: i64::try_from(ready_ids.len()).unwrap_or(i64::MAX),
            error: Some(error.code().to_string()),
        });
    }
    let mut exported = 0_i64;
    let mut failed = 0_i64;
    let mut first_error = None;
    for meeting_id in ready_ids {
        match export::export_meeting_to_directory(db, &meeting_id, directory, locale, now) {
            Ok(_) => exported += 1,
            Err(error) => {
                failed += 1;
                if first_error.is_none() {
                    first_error = Some(error.code().to_string());
                }
            }
        }
    }
    Ok(ExportAllResult {
        exported,
        failed,
        error: first_error,
    })
}

/// Retry automatic export into the saved folder.
pub fn retry_auto_export(
    db: &Database,
    meeting_id: &str,
    now: &str,
) -> Result<ExportResult, UiError> {
    ensure_valid_id(meeting_id)?;
    let settings = db.with_conn(|conn| SettingsRepo::export_settings(conn))?;
    let Some(directory) = settings.directory.as_deref() else {
        return Err(UiError::new(UiErrorCode::ExportDirMissing));
    };
    let files = export::export_meeting_to_directory(
        db,
        meeting_id,
        Path::new(directory),
        ExportLocale::parse(&settings.locale),
        now,
    )
    .map_err(UiError::from_auto_export)?;
    Ok(ExportResult {
        json_file: files.json_file,
        markdown_file: files.markdown_file,
    })
}

/// Re-export one meeting when automatic folder export is enabled.
pub fn reexport_meeting(db: &Database, meeting_id: &str, now: &str) -> Vec<AutoExportFailure> {
    export::reexport_if_enabled(db, &[meeting_id.to_string()], now)
}

/// IDs of ready meetings linked to any of the people. Best effort: lookup
/// errors are logged as stable text and never fail the user action.
pub fn ready_meeting_ids_for_person(db: &Database, person_ids: &[&str]) -> Vec<String> {
    match export::ready_meeting_ids_for_people(db, person_ids) {
        Ok(ids) => ids,
        Err(error) => {
            eprintln!("auto export meeting lookup skipped: {error}");
            Vec::new()
        }
    }
}

pub fn reexport_meeting_ids(
    db: &Database,
    meeting_ids: &[String],
    now: &str,
) -> Vec<AutoExportFailure> {
    export::reexport_if_enabled(db, meeting_ids, now)
}

/// Re-export all ready meetings where the given people appear.
pub fn reexport_person_meetings(
    db: &Database,
    person_ids: &[&str],
    now: &str,
) -> Vec<AutoExportFailure> {
    let ids = ready_meeting_ids_for_person(db, person_ids);
    reexport_meeting_ids(db, &ids, now)
}

pub fn cluster_person_id(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
) -> Result<Option<String>, UiError> {
    ensure_valid_id(meeting_id)?;
    let cluster =
        db.with_conn(|conn| MeetingSpeakersRepo::get_by_label(conn, meeting_id, local_label))?;
    Ok(cluster.and_then(|cluster| cluster.person_id))
}

/// Re-export meetings touched by a rename of the person linked to a cluster.
pub fn reexport_person_from_cluster(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    now: &str,
) -> Vec<AutoExportFailure> {
    match cluster_person_id(db, meeting_id, local_label) {
        Ok(Some(person_id)) => reexport_person_meetings(db, &[person_id.as_str()], now),
        _ => reexport_meeting(db, meeting_id, now),
    }
}

/// Assign a speaker and refresh automatic exports of that meeting.
pub fn assign_speaker_and_export(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    person_id: &str,
    now: &str,
) -> Result<(MeetingDetail, Vec<AutoExportFailure>), UiError> {
    let detail = assign_speaker(db, meeting_id, local_label, person_id, now)?;
    let failures = reexport_meeting(db, meeting_id, now);
    Ok((detail, failures))
}

pub fn create_speaker_person_and_export(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    name: Option<&str>,
    now: &str,
) -> Result<(MeetingDetail, Vec<AutoExportFailure>), UiError> {
    let detail = create_speaker_person(db, meeting_id, local_label, name, now)?;
    let failures = reexport_meeting(db, meeting_id, now);
    Ok((detail, failures))
}

pub fn rename_speaker_person_and_export(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    name: &str,
    now: &str,
) -> Result<(MeetingDetail, Vec<AutoExportFailure>), UiError> {
    let detail = rename_speaker_person(db, meeting_id, local_label, name, now)?;
    let failures = reexport_person_from_cluster(db, meeting_id, local_label, now);
    Ok((detail, failures))
}

pub fn mark_speaker_unknown_and_export(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    now: &str,
) -> Result<(MeetingDetail, Vec<AutoExportFailure>), UiError> {
    let detail = mark_speaker_unknown(db, meeting_id, local_label, now)?;
    let failures = reexport_meeting(db, meeting_id, now);
    Ok((detail, failures))
}

pub fn merge_speakers_and_export(
    db: &Database,
    audio: &AudioImporter,
    meeting_id: &str,
    local_labels: &[String],
    now: &str,
) -> Result<(ClusterEditResult, Vec<AutoExportFailure>), UiError> {
    let result = merge_speakers(db, audio, meeting_id, local_labels, now)?;
    let failures = reexport_meeting(db, meeting_id, now);
    Ok((result, failures))
}

pub fn split_speaker_and_export(
    db: &Database,
    audio: &AudioImporter,
    diarizer: Option<&Diarizer>,
    meeting_id: &str,
    local_label: &str,
    ranges: &[TimeRangeInput],
    now: &str,
) -> Result<(ClusterEditResult, Vec<AutoExportFailure>), UiError> {
    let result = split_speaker(db, audio, diarizer, meeting_id, local_label, ranges, now)?;
    let failures = reexport_meeting(db, meeting_id, now);
    Ok((result, failures))
}

pub fn unmatch_speaker_and_export(
    db: &Database,
    audio: &AudioImporter,
    meeting_id: &str,
    local_label: &str,
    now: &str,
) -> Result<(MeetingDetail, Vec<AutoExportFailure>), UiError> {
    let detail = unmatch_speaker(db, audio, meeting_id, local_label, now)?;
    let failures = reexport_meeting(db, meeting_id, now);
    Ok((detail, failures))
}

pub fn update_person_and_export(
    db: &Database,
    person_id: &str,
    input: PersonUpdateInput,
    now: &str,
) -> Result<(PersonDetail, Vec<AutoExportFailure>), UiError> {
    let detail = update_person(db, person_id, input, now)?;
    let failures = reexport_person_meetings(db, &[person_id], now);
    Ok((detail, failures))
}

pub fn merge_people_and_export(
    db: &Database,
    audio: &AudioImporter,
    source_person_id: &str,
    target_person_id: &str,
    now: &str,
) -> Result<(MergePeopleResult, Vec<AutoExportFailure>), UiError> {
    let result = merge_people(db, audio, source_person_id, target_person_id, now)?;
    let failures = reexport_person_meetings(db, &[target_person_id], now);
    Ok((result, failures))
}

pub fn delete_person_and_export(
    db: &Database,
    audio: &AudioImporter,
    person_id: &str,
    now: &str,
) -> Result<Vec<AutoExportFailure>, UiError> {
    let meeting_ids = ready_meeting_ids_for_person(db, &[person_id]);
    delete_person(db, audio, person_id, now)?;
    Ok(reexport_meeting_ids(db, &meeting_ids, now))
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
    runtime: &Runtime,
    secrets: &dyn SecretStore,
    paths: &AppPaths,
    env: &EnvSettings,
) -> Result<RuntimeStatus, UiError> {
    let (settings, models) = load_settings_context(db, secrets, paths, env)?;
    let snapshot = runtime.snapshot();
    let stale_profiles = stale_profile_count(db)?;
    Ok(build_runtime_status(
        &settings,
        &models,
        &snapshot,
        stale_profiles,
        runtime.is_migrating(),
        env,
    ))
}

/// Full safe settings DTO for the settings screen.
pub fn settings_view(
    db: &Database,
    runtime: &Runtime,
    secrets: &dyn SecretStore,
    paths: &AppPaths,
    env: &EnvSettings,
) -> Result<SettingsView, UiError> {
    let (settings, models) = load_settings_context(db, secrets, paths, env)?;
    let snapshot = runtime.snapshot();
    let stale_profiles = stale_profile_count(db)?;
    let active_jobs = db.with_conn(|conn| JobsRepo::count_active(conn))?;
    let source = settings.asr_source(db).map_err(UiError::from_settings)?;
    let asr_error = snapshot.asr_error.map(|issue| issue.code().to_string());
    let diarizer_error = snapshot
        .diarizer_error
        .map(|issue| issue.code().to_string());

    Ok(SettingsView {
        onboarding_completed: settings.onboarding_completed,
        asr: AsrSettingsView {
            provider: settings.asr.provider.clone(),
            base_url: settings.asr.base_url.clone(),
            model: settings.asr.model.clone(),
            language: settings.asr.language.clone(),
            api_key_set: settings.asr.api_key_set,
            source,
            mode: settings.asr.mode(),
            consent_given: settings.asr.consent,
            consent_required: settings.asr.consent_required(),
            error: asr_error,
        },
        retention: RetentionSettingsView {
            mode: settings.retention.mode,
            days: settings.retention.audio_retention_days,
            max_days: retention::MAX_AUDIO_RETENTION_DAYS,
        },
        export: export_view(db)?,
        import_folder: import_folder_view(db)?,
        identity: identity_view(&settings.identity),
        models: ModelsView {
            active: Some(models.active.id.to_string()),
            segmentation: model_option_view(&models.segmentation),
            embedding: models.embeddings.iter().map(model_option_view).collect(),
            diarizer_error,
        },
        asr_models: asr_models_view(&settings, paths, env),
        diagnostics: DiagnosticsView {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            schema_version: db.schema_version()?,
            stale_profiles,
            active_jobs,
        },
    })
}

fn export_view(db: &Database) -> Result<ExportSettingsView, UiError> {
    let settings = db.with_conn(|conn| SettingsRepo::export_settings(conn))?;
    let ready_ids = db.with_conn(|conn| MeetingsRepo::list_ready_ids(conn))?;
    let (dir_available, dir_error) = match settings.directory.as_deref() {
        Some(directory) => match export::resolve_directory(Path::new(directory)) {
            Ok(_) => (true, None),
            Err(error) => (false, Some(error.code().to_string())),
        },
        None => (false, None),
    };
    Ok(ExportSettingsView {
        dir: settings.directory,
        auto: settings.auto,
        locale: settings.locale,
        ready_count: i64::try_from(ready_ids.len()).unwrap_or(i64::MAX),
        dir_available,
        dir_error,
    })
}

fn import_folder_view(db: &Database) -> Result<ImportFolderSettingsView, UiError> {
    let directory = db.with_conn(|conn| SettingsRepo::import_dir(conn))?;
    let new_count = db.with_conn(|conn| WatchedFilesRepo::count_new(conn))?;
    let (dir_available, dir_error) = match directory.as_deref() {
        Some(dir) => match watch::validate_directory(Path::new(dir)) {
            Ok(_) => (true, None),
            Err(error) => (false, Some(UiError::from_watch(error).code_string())),
        },
        None => (false, None),
    };
    Ok(ImportFolderSettingsView {
        dir: directory,
        dir_available,
        dir_error,
        new_count,
        extensions: watch::SUPPORTED_EXTENSIONS
            .iter()
            .map(|extension| (*extension).to_string())
            .collect(),
    })
}

/// Validate and persist the incoming-recordings folder. The path is stored
/// canonically and never returned in errors.
pub fn save_import_folder(db: &Database, directory: Option<String>) -> Result<(), UiError> {
    let directory = match directory {
        Some(raw) if !raw.trim().is_empty() => {
            let canonical =
                watch::validate_directory(Path::new(raw.trim())).map_err(UiError::from_watch)?;
            Some(canonical.to_string_lossy().into_owned())
        }
        _ => None,
    };
    let previous = db.with_conn(|conn| SettingsRepo::import_dir(conn))?;
    db.with_conn(|conn| SettingsRepo::set_import_dir(conn, directory.as_deref()))?;
    if previous != directory {
        // Pending rows belong to the previous folder: drop them so the counter
        // does not show files from a folder the user no longer watches. The
        // next scan re-discovers files that are present in the new folder.
        db.with_conn(|conn| WatchedFilesRepo::delete_new_except(conn, &BTreeSet::new()))?;
    }
    Ok(())
}

fn candidate_view(row: crate::db::watched_files::WatchedFile) -> ImportCandidateView {
    ImportCandidateView {
        fingerprint: row.fingerprint,
        file_name: row.file_name,
        size_bytes: row.size_bytes,
        modified_at: row.modified_at,
    }
}

fn empty_scan(dir_available: bool, dir_error: Option<String>) -> WatchScanResult {
    WatchScanResult {
        candidates: Vec::new(),
        new_count: 0,
        dir_available,
        dir_error,
    }
}

fn watch_snapshot(
    db: &Database,
    dir_available: bool,
    dir_error: Option<String>,
) -> Result<WatchScanResult, UiError> {
    let candidates: Vec<ImportCandidateView> = db
        .with_conn(|conn| WatchedFilesRepo::list_new(conn))?
        .into_iter()
        .map(candidate_view)
        .collect();
    let new_count = i64::try_from(candidates.len()).unwrap_or(i64::MAX);
    Ok(WatchScanResult {
        candidates,
        new_count,
        dir_available,
        dir_error,
    })
}

/// Scan the configured folder, upsert fingerprints and return the new files
/// that are currently present. The scan never runs concurrently with itself.
pub fn scan_import_folder(
    db: &Database,
    now: &str,
    gate: &watch::ScanGate,
) -> Result<WatchScanResult, UiError> {
    let directory = db.with_conn(|conn| SettingsRepo::import_dir(conn))?;
    let Some(directory) = directory else {
        return Ok(empty_scan(false, None));
    };
    let now_ms = queue::parse_rfc3339_ms(now).ok_or_else(UiError::internal)?;
    let Some(_guard) = gate.try_begin() else {
        // Another scan is in flight: report the current database snapshot.
        return watch_snapshot(db, true, None);
    };
    let canonical = match watch::validate_directory(Path::new(&directory)) {
        Ok(path) => path,
        Err(error) => {
            let code = UiError::from_watch(error).code_string();
            return Ok(empty_scan(false, Some(code)));
        }
    };
    let scanned = match watch::scan_directory(&canonical, now_ms) {
        Ok(files) => files,
        Err(error) => {
            let code = UiError::from_watch(error).code_string();
            return Ok(empty_scan(false, Some(code)));
        }
    };
    let present: BTreeSet<String> = scanned
        .iter()
        .map(|file| file.fingerprint.clone())
        .collect();
    db.with_conn(|conn| {
        for file in &scanned {
            WatchedFilesRepo::upsert(
                conn,
                &WatchedFileInput {
                    fingerprint: file.fingerprint.clone(),
                    file_name: file.file_name.clone(),
                    path: file.path.clone(),
                    size_bytes: file.size_bytes,
                    modified_at: file.modified_at.clone(),
                },
                now,
            )?;
        }
        WatchedFilesRepo::delete_new_except(conn, &present)?;
        Ok(())
    })?;
    let candidates: Vec<ImportCandidateView> = db
        .with_conn(|conn| WatchedFilesRepo::list_new(conn))?
        .into_iter()
        .map(candidate_view)
        .collect();
    let new_count = i64::try_from(candidates.len()).unwrap_or(i64::MAX);
    Ok(WatchScanResult {
        candidates,
        new_count,
        dir_available: true,
        dir_error: None,
    })
}

/// Import one watched recording and optionally queue it for processing.
///
/// The file must still exist inside the configured folder and keep the same
/// fingerprint that was recorded by the scan.
pub fn import_from_watch(
    db: &Database,
    audio: &AudioImporter,
    runtime_status: RuntimeStatus,
    fingerprint: &str,
    start: bool,
    now: &str,
) -> Result<MeetingDetail, UiError> {
    let directory = db
        .with_conn(|conn| SettingsRepo::import_dir(conn))?
        .ok_or_else(|| UiError::new(UiErrorCode::ImportDirMissing))?;
    let row = db
        .with_conn(|conn| WatchedFilesRepo::find_by_fingerprint(conn, fingerprint))?
        .ok_or_else(|| UiError::new(UiErrorCode::SourceNotFound))?;
    if row.status != WatchedStatus::New {
        return Err(UiError::new(UiErrorCode::WatchFileNotNew));
    }
    let canonical_dir =
        watch::validate_directory(Path::new(&directory)).map_err(UiError::from_watch)?;
    let path = watch::resolve_watched_path(&canonical_dir, Path::new(&row.path))
        .map_err(UiError::from_watch)?;
    let current =
        watch::fingerprint(&path).map_err(|_| UiError::new(UiErrorCode::SourceNotFound))?;
    if current != row.fingerprint {
        return Err(UiError::new(UiErrorCode::WatchFileChanged));
    }
    if start {
        ensure_runtime_ready(&runtime_status)?;
    }
    let imported = import_meeting(db, audio, &path, now)?;
    let meeting_id = imported.id;
    db.with_conn(|conn| WatchedFilesRepo::mark_imported(conn, &row.fingerprint, &meeting_id, now))?;
    if start {
        start_meeting(db, &meeting_id, now, runtime_status)
    } else {
        meeting_detail(db, &meeting_id)
    }
}

/// Mark a candidate as skipped so it is not offered again.
pub fn ignore_watched_file(db: &Database, fingerprint: &str, now: &str) -> Result<(), UiError> {
    let row = db
        .with_conn(|conn| WatchedFilesRepo::find_by_fingerprint(conn, fingerprint))?
        .ok_or_else(|| UiError::new(UiErrorCode::SourceNotFound))?;
    match row.status {
        WatchedStatus::Ignored => Ok(()),
        WatchedStatus::Imported => Err(UiError::new(UiErrorCode::WatchFileNotNew)),
        WatchedStatus::New => {
            db.with_conn(|conn| WatchedFilesRepo::mark_ignored(conn, fingerprint, now))?;
            Ok(())
        }
    }
}

/// Metadata-only model discovery. This never uploads audio, creates a job or
/// writes to SQLite/keychain: it only calls `GET {base}/models`.
///
/// The request key is the write-only `input.api_key`, then the stored keychain
/// key, then the environment fallback. A successful probe is not persisted.
pub async fn probe_asr_models(
    secrets: &dyn SecretStore,
    env: &EnvSettings,
    input: AsrProbeInput,
) -> Result<Vec<String>, UiError> {
    let api_key = input
        .api_key
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| settings::effective_key(secrets, env));
    let probe =
        AsrProbe::new(&input.base_url, api_key.as_deref()).map_err(UiError::from_asr_probe)?;
    probe.list_models().await.map_err(UiError::from_asr_probe)
}

/// Persist ASR settings and swap the client in the runtime. Revoking consent
/// for a remote endpoint also cooperatively cancels active jobs.
pub fn save_asr_settings(
    db: &Database,
    runtime: &Runtime,
    secrets: &dyn SecretStore,
    env: &EnvSettings,
    paths: &AppPaths,
    input: AsrSettingsInput,
    now: &str,
) -> Result<(), UiError> {
    let previous = settings::load_asr(db, secrets, env).map_err(UiError::from_settings)?;
    let (updated, client, local_result) =
        settings::save_asr(db, secrets, env, input, &paths.app_data)
            .map_err(UiError::from_settings)?;
    let (local_client, local_error) = match local_result {
        Ok(local) => {
            let missing = updated.is_local_whisper() && local.is_none();
            (
                local,
                missing.then_some(crate::runtime::RuntimeIssue::AsrModelMissing),
            )
        }
        Err(error) => (
            None,
            Some(match error {
                local_asr::LocalAsrError::EngineMissing => {
                    crate::runtime::RuntimeIssue::AsrEngineMissing
                }
                local_asr::LocalAsrError::ModelMissing => {
                    crate::runtime::RuntimeIssue::AsrModelMissing
                }
                local_asr::LocalAsrError::ModelCorrupt => {
                    crate::runtime::RuntimeIssue::AsrModelCorrupt
                }
                _ => crate::runtime::RuntimeIssue::AsrBuildFailed,
            }),
        ),
    };
    runtime.replace_asr_state(from_clients(client, local_client), local_error);
    if updated.mode() == AsrMode::Remote && !updated.consent && previous.consent {
        cancel_active_jobs(db, now)?;
    }
    Ok(())
}

pub fn clear_asr_api_key(
    db: &Database,
    runtime: &Runtime,
    secrets: &dyn SecretStore,
    env: &EnvSettings,
    paths: &AppPaths,
) -> Result<(), UiError> {
    settings::clear_api_key(db, secrets, env).map_err(UiError::from_settings)?;
    let (client, local_client) = settings::build_current_asr(db, secrets, env, &paths.app_data)
        .map_err(UiError::from_settings)?;
    let current = settings::load_asr(db, secrets, env).map_err(UiError::from_settings)?;
    let local_missing = current.is_local_whisper() && local_client.is_none();
    runtime.replace_asr_state(
        from_clients(client, local_client),
        local_missing.then_some(crate::runtime::RuntimeIssue::AsrModelMissing),
    );
    Ok(())
}

/// Delete one downloaded Whisper model. If it was the active local model the
/// setting is cleared; existing meetings keep their provenance.
pub fn delete_asr_model(
    db: &Database,
    runtime: &Runtime,
    secrets: &dyn SecretStore,
    env: &EnvSettings,
    paths: &AppPaths,
    model_id: &str,
) -> Result<(), UiError> {
    let current = settings::load_asr(db, secrets, env).map_err(UiError::from_settings)?;
    let removed = settings::models_download::delete_asr_model(&paths.app_data, model_id)
        .map_err(UiError::from_asr_model_download)?;
    if removed && current.is_local_whisper() && current.local_model_id() == Some(model_id) {
        settings::clear_asr_model(db).map_err(UiError::from_settings)?;
        runtime.replace_asr_state(None, Some(crate::runtime::RuntimeIssue::AsrModelMissing));
    }
    Ok(())
}

pub fn save_retention_settings(
    db: &Database,
    mode: crate::retention::RetentionMode,
    days: u32,
) -> Result<(), UiError> {
    settings::save_retention(db, mode, days).map_err(UiError::from_settings)?;
    Ok(())
}

pub fn preview_retention_change(
    db: &Database,
    days: u32,
    now: &str,
) -> Result<RetentionPreview, UiError> {
    let preview = retention::preview(db, days, now).map_err(UiError::from_retention)?;
    Ok(RetentionPreview {
        days: preview.days,
        affected: usize_to_u32(preview.affected),
        expired: usize_to_u32(preview.expired),
        skipped_busy: usize_to_u32(preview.skipped_busy),
    })
}

pub fn apply_retention_to_existing(
    db: &Database,
    audio: &AudioImporter,
    days: u32,
    now: &str,
) -> Result<RetentionApplyReport, UiError> {
    let report = retention::apply_to_existing(db, &audio.audio_dir(), days, now)
        .map_err(UiError::from_retention)?;
    Ok(RetentionApplyReport {
        days: report.days,
        updated: usize_to_u32(report.updated),
        expired: usize_to_u32(report.expired),
        skipped_busy: usize_to_u32(report.skipped_busy),
        cleanup: CleanupView {
            due: usize_to_u32(report.cleanup.due),
            deleted: usize_to_u32(report.cleanup.deleted),
            missing: usize_to_u32(report.cleanup.missing),
            skipped: usize_to_u32(report.cleanup.skipped),
            failed: usize_to_u32(report.cleanup.failed),
            orphans_removed: usize_to_u32(report.cleanup.orphans_removed),
            partials_removed: usize_to_u32(report.cleanup.partials_removed),
        },
    })
}

pub fn save_identity_settings(db: &Database, input: IdentitySettingsInput) -> Result<(), UiError> {
    settings::save_identity(db, input).map_err(UiError::from_settings)?;
    Ok(())
}

pub fn set_onboarding_completed(db: &Database, completed: bool) -> Result<(), UiError> {
    settings::complete_onboarding(db, completed).map_err(UiError::from_settings)?;
    Ok(())
}

pub fn model_migration_preview(
    db: &Database,
    paths: &AppPaths,
    env: &EnvSettings,
    model_id: &str,
) -> Result<ModelMigrationPreview, UiError> {
    let (target, models) = resolve_target_model(model_id, paths, env)?;
    if !models
        .active_embedding()
        .is_some_and(|option| option.installed)
    {
        return Err(UiError::new(UiErrorCode::ModelNotInstalled));
    }
    let preview = migration::preview(db, &target).map_err(UiError::from_migration)?;
    Ok(ModelMigrationPreview {
        from: preview.from.map(|model| model.model),
        to: target.model,
        stale: preview.stale,
        reembeddable: preview.reembeddable,
        without_audio: preview.without_audio,
        active_jobs: preview.active_jobs,
    })
}

/// Run an explicit model migration. The diarizer is built from the target
/// catalog entry and swapped into the runtime only after the registry update
/// commits.
pub fn migrate_embedding_model(
    db: &Database,
    runtime: &Runtime,
    paths: &AppPaths,
    env: &EnvSettings,
    model_id: &str,
    archive_missing_audio: bool,
    now: &str,
) -> Result<ModelMigrationReport, UiError> {
    let (target, models) = resolve_target_model(model_id, paths, env)?;
    let segmentation = models
        .segmentation_path()
        .ok_or_else(|| UiError::new(UiErrorCode::ModelNotInstalled))?;
    let embedding = models
        .embedding_path()
        .ok_or_else(|| UiError::new(UiErrorCode::ModelNotInstalled))?;

    if db.with_conn(|conn| JobsRepo::count_active(conn))? > 0 {
        return Err(UiError::new(UiErrorCode::ModelMigrationBusy));
    }
    if !runtime.begin_migration() {
        return Err(UiError::new(UiErrorCode::ModelMigrationBusy));
    }

    let result = runtime.with_pipeline_write(|| {
        if db.with_conn(|conn| JobsRepo::count_active(conn))? > 0 {
            return Err(UiError::new(UiErrorCode::ModelMigrationBusy));
        }
        let config = crate::runtime::diarize_config(segmentation, embedding, &models, env);
        let diarizer =
            Diarizer::new(config).map_err(|_| UiError::new(UiErrorCode::ModelUnavailable))?;
        let dim = diarizer
            .embedding_dim()
            .map_err(|_| UiError::new(UiErrorCode::ModelUnavailable))?;
        if usize::try_from(target.dim).ok() != Some(dim) {
            return Err(UiError::new(UiErrorCode::ModelIncompatible));
        }
        let report = migration::migrate(db, &diarizer, &target, archive_missing_audio, now)
            .map_err(UiError::from_migration)?;
        runtime.replace_diarizer(Arc::new(diarizer));
        Ok(ModelMigrationReport {
            from: report.from.map(|model| model.model),
            to: report.to.model,
            stale: report.stale,
            reembedded: report.reembedded,
            archived: report.archived,
            skipped: report.skipped,
            failed: report.failed,
        })
    });
    runtime.end_migration();
    result
}

fn load_settings_context(
    db: &Database,
    secrets: &dyn SecretStore,
    paths: &AppPaths,
    env: &EnvSettings,
) -> Result<(AppSettings, settings::ModelResolution), UiError> {
    let settings = AppSettings::load(db, secrets, env).map_err(UiError::from_settings)?;
    let models = model_catalog::resolve(
        settings.active_model.as_ref(),
        env,
        &paths.app_data,
        paths.resource.as_deref(),
    );
    Ok((settings, models))
}

fn resolve_target_model(
    model_id: &str,
    paths: &AppPaths,
    env: &EnvSettings,
) -> Result<(EmbeddingModel, settings::ModelResolution), UiError> {
    let definition = model_catalog::embedding_definition(model_id)
        .ok_or_else(|| UiError::new(UiErrorCode::ModelUnavailable))?;
    let target = EmbeddingModel {
        model: definition.id.to_string(),
        version: definition.version.to_string(),
        dim: definition.dim,
    };
    // Resolve with the target as active so the env override applies to it.
    let models = model_catalog::resolve(
        Some(&target),
        env,
        &paths.app_data,
        paths.resource.as_deref(),
    );
    Ok((target, models))
}

fn build_runtime_status(
    settings: &AppSettings,
    models: &settings::ModelResolution,
    snapshot: &crate::runtime::RuntimeSnapshot,
    stale_profiles: i64,
    migrating: bool,
    env: &EnvSettings,
) -> RuntimeStatus {
    RuntimeStatus {
        asr_configured: snapshot.asr.is_some(),
        local_asr_configured: snapshot
            .asr
            .as_ref()
            .is_some_and(|transcriber| transcriber.is_local()),
        asr_engine_available: local_asr::engine_available(
            env.get(crate::asr::ENV_WHISPER).as_deref(),
        ),
        active_asr_model: settings.asr.local_model_id().map(str::to_string),
        diarizer_configured: snapshot.diarizer.is_some(),
        asr_mode: settings.asr.mode(),
        asr_consent_required: settings.asr.consent_required(),
        active_embedding_model: Some(
            settings
                .active_model
                .as_ref()
                .map(|model| model.model.clone())
                .unwrap_or_else(|| models.active.id.to_string()),
        ),
        models_ready: models.compatible() && snapshot.diarizer.is_some(),
        migrating,
        stale_profiles,
        audio_retention_days: settings.retention.audio_retention_days,
        onboarding_completed: settings.onboarding_completed,
        asr_error: snapshot.asr_error.map(|issue| issue.code().to_string()),
        diarizer_error: snapshot
            .diarizer_error
            .map(|issue| issue.code().to_string()),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

fn stale_profile_count(db: &Database) -> Result<i64, UiError> {
    Ok(db.with_conn(|conn| {
        VoiceProfilesRepo::list_all(conn).map(|profiles| {
            profiles
                .iter()
                .filter(|profile| profile.status == ProfileStatus::Stale)
                .count() as i64
        })
    })?)
}

fn asr_models_view(settings: &AppSettings, paths: &AppPaths, env: &EnvSettings) -> AsrModelsView {
    let active = settings.asr.local_model_id();
    let resolved = asr_catalog::resolve(&paths.app_data, active);
    AsrModelsView {
        engine_version: asr_catalog::engine_version().to_string(),
        engine_available: local_asr::engine_available(env.get(crate::asr::ENV_WHISPER).as_deref()),
        active: resolved.active.map(|model| model.id.clone()),
        models: resolved
            .models
            .iter()
            .map(|option| AsrModelOptionView {
                id: option.definition.id.clone(),
                label: option.definition.label.clone(),
                version: option.definition.version.clone(),
                size_bytes: option.definition.size,
                license: option.definition.license.clone(),
                languages: option.definition.languages.clone(),
                ram_mb: option.definition.ram_mb,
                speed_rtf: option.definition.speed_rtf,
                installed: option.installed(),
                corrupt: option.corrupt(),
                active: option.active,
                downloadable: option.definition.downloadable,
                bundled: option.definition.bundled,
            })
            .collect(),
    }
}

fn identity_view(settings: &IdentitySettings) -> IdentitySettingsView {
    IdentitySettingsView {
        score_auto: settings.score_auto,
        margin_auto: settings.margin_auto,
        score_review: settings.score_review,
        min_speech_auto_ms: settings.min_speech_auto_ms,
        min_speech_profile_ms: settings.min_speech_profile_ms,
        min_speech_match_ms: settings.min_speech_match_ms,
        quality_profile_min: settings.quality_profile_min,
        quality_auto_min: settings.quality_auto_min,
        max_profiles_per_person: settings.max_profiles_per_person,
        top_candidates: settings.top_candidates,
    }
}

fn model_option_view(option: &settings::ModelOption) -> ModelOptionView {
    ModelOptionView {
        id: option.definition.id.to_string(),
        label: option.definition.label.to_string(),
        version: option.definition.version.to_string(),
        dim: option.definition.dim,
        license: option.definition.license.to_string(),
        license_url: option.definition.license_url.to_string(),
        installed: option.installed,
        compatible: option.compatible,
        active: option.active,
        size_bytes: option.size_bytes,
        bundled: option.definition.bundled,
        downloadable: option.definition.downloadable,
        download_size_bytes: settings::models_download::expected_size(option.definition.id),
    }
}

fn usize_to_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn cancel_active_jobs(db: &Database, now: &str) -> Result<(), UiError> {
    let jobs = db.with_conn(|conn| JobsRepo::list_active(conn))?;
    for job in jobs {
        queue::cancel(db, job.id, now)?;
    }
    Ok(())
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
        created_at: job.created_at.clone(),
        updated_at: job.updated_at.clone(),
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
