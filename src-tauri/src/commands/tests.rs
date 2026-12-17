use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;

use serde_json::json;

use crate::audio::AudioImporter;
use crate::db::Database;
use crate::db::jobs::{JobUpdate, JobsRepo, NewJob};
use crate::db::meeting_speakers::{MeetingSpeakersRepo, NewMeetingSpeaker, SpeakerLinkUpdate};
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{
    Candidate as DbCandidate, EmbeddingModel, HistoryAction, HistoryActor, JobStatus, LinkSource,
    MeetingStatus, ProfileStatus, SpeakerLinkEventDraft, SpeakerStatus, TimeRange, Word,
};
use crate::db::people::{NewPerson, PeopleRepo};
use crate::db::profiles::{NewVoiceProfile, VoiceProfilesRepo};
use crate::db::segments::{NewSegment, SegmentsRepo};
use crate::db::settings::SettingsRepo;
use crate::db::watched_files::{WatchedFileInput, WatchedFilesRepo, WatchedStatus};
use crate::queue;
use crate::runtime::Runtime;
use crate::settings::{
    AppSettings, AsrMode, AsrSettingsInput, EnvSettings, MemorySecretStore, SecretStore,
    models as model_catalog,
};
use crate::watch;

use super::dto::RuntimeStatus;
use super::error::{UiError, UiErrorCode};
use super::service;

const AT: &str = "2026-12-05T00:00:00Z";
const LATER: &str = "2026-12-05T00:00:30Z";
const MEETING: &str = "meeting_01";

/// Isolated app-data root for tests that only need the `voices/` location.
fn test_audio() -> (tempfile::TempDir, AudioImporter) {
    let directory = tempfile::tempdir().expect("tempdir");
    let importer = AudioImporter::new(directory.path().join("appdata"));
    (directory, importer)
}

fn runtime(asr: bool, diarizer: bool) -> RuntimeStatus {
    RuntimeStatus {
        asr_configured: asr,
        local_asr_configured: false,
        asr_engine_available: false,
        active_asr_model: None,
        diarizer_configured: diarizer,
        asr_mode: AsrMode::NotConfigured,
        asr_consent_required: false,
        active_embedding_model: Some("wespeaker-resnet34-lm".to_string()),
        models_ready: diarizer,
        migrating: false,
        stale_profiles: 0,
        audio_retention_days: 7,
        onboarding_completed: false,
        asr_error: None,
        diarizer_error: None,
        app_version: "0.1.0".to_string(),
    }
}

fn new_meeting(
    id: &str,
    started_at: &str,
    status: MeetingStatus,
    audio_path: Option<&str>,
) -> NewMeeting {
    NewMeeting {
        id: id.to_string(),
        title: Some(format!("Synthetic {id}")),
        started_at: started_at.to_string(),
        duration_ms: 60_000,
        status,
        language: Some("en".to_string()),
        asr_provider: None,
        asr_model: None,
        audio_path: audio_path.map(str::to_string),
        audio_delete_after: None,
    }
}

fn create_meeting(db: &Database, meeting: NewMeeting) {
    db.with_conn(|conn| MeetingsRepo::create(conn, &meeting))
        .expect("meeting");
}

fn create_job(
    db: &Database,
    meeting_id: &str,
    status: JobStatus,
    attempts: i64,
    next_retry_at: Option<&str>,
) -> crate::db::models::Job {
    db.with_conn(|conn| {
        JobsRepo::create(
            conn,
            &NewJob {
                meeting_id: Some(meeting_id.to_string()),
                job_type: queue::JOB_TYPE_PIPELINE.to_string(),
                status,
                progress: 0.5,
                error: None,
                attempts,
                next_retry_at: next_retry_at.map(str::to_string),
                created_at: AT.to_string(),
            },
        )
    })
    .expect("job")
}

fn tools_available() -> bool {
    ["ffmpeg", "ffprobe"].iter().all(|tool| {
        Command::new(tool)
            .arg("-version")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    })
}

fn write_synthetic_wav(path: &Path) {
    const SAMPLE_RATE: u32 = 8_000;
    const CHANNELS: u16 = 2;
    const FRAMES: u32 = 4_000;
    let data_len = FRAMES * u32::from(CHANNELS) * 2;

    let mut file = fs::File::create(path).expect("create wav");
    file.write_all(b"RIFF").expect("riff");
    file.write_all(&(36 + data_len).to_le_bytes())
        .expect("riff size");
    file.write_all(b"WAVEfmt ").expect("wave fmt");
    file.write_all(&16_u32.to_le_bytes()).expect("fmt size");
    file.write_all(&1_u16.to_le_bytes()).expect("pcm");
    file.write_all(&CHANNELS.to_le_bytes()).expect("channels");
    file.write_all(&SAMPLE_RATE.to_le_bytes()).expect("rate");
    file.write_all(&(SAMPLE_RATE * u32::from(CHANNELS) * 2).to_le_bytes())
        .expect("byte rate");
    file.write_all(&(CHANNELS * 2).to_le_bytes())
        .expect("block align");
    file.write_all(&16_u16.to_le_bytes()).expect("bits");
    file.write_all(b"data").expect("data");
    file.write_all(&data_len.to_le_bytes()).expect("data size");

    for frame in 0..FRAMES {
        let time = frame as f32 / SAMPLE_RATE as f32;
        let value =
            ((time * 440.0 * std::f32::consts::TAU).sin() * 0.25 * f32::from(i16::MAX)) as i16;
        let bytes = value.to_le_bytes();
        file.write_all(&bytes).expect("left");
        file.write_all(&bytes).expect("right");
    }
}

// ---------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------

#[test]
fn import_creates_meeting_and_normalized_audio() {
    if !tools_available() {
        eprintln!("skipping ffmpeg integration test: tools are not available");
        return;
    }
    let directory = tempfile::tempdir().expect("tempdir");
    let source = directory.path().join("Synthetic sync.wav");
    write_synthetic_wav(&source);
    let importer = AudioImporter::new(directory.path().join("appdata"));
    let db = Database::open_in_memory().expect("open db");
    db.with_conn(|conn| SettingsRepo::set_retention_mode(conn, "days"))
        .expect("days mode");

    let item = service::import_meeting(&db, &importer, &source, AT).expect("import");
    assert!(item.id.starts_with("mtg_"));
    assert_eq!(item.title.as_deref(), Some("Synthetic sync"));
    assert_eq!(item.status, MeetingStatus::Imported);
    assert!(item.audio_available);
    assert!(item.job.is_none());
    assert!((400..=600).contains(&item.duration_ms));

    let meeting = db
        .with_conn(|conn| MeetingsRepo::get(conn, &item.id))
        .expect("lookup")
        .expect("meeting");
    let audio_path = meeting.audio_path.expect("audio path");
    assert!(audio_path.ends_with(&format!("{}.wav", item.id)));
    assert!(Path::new(&audio_path).is_file());
    assert_eq!(
        meeting.audio_delete_after.as_deref(),
        Some("2026-12-12T00:00:00Z")
    );

    let serialized = serde_json::to_value(&item).expect("serialize");
    assert!(serialized.get("audioPath").is_none());
    assert!(serialized.get("audio_path").is_none());
    assert!(serialized.get("embedding").is_none());

    assert_eq!(service::list_meetings(&db).expect("list").len(), 1);
}

#[test]
fn failed_import_does_not_leave_a_meeting_or_wav() {
    if !tools_available() {
        eprintln!("skipping ffmpeg integration test: tools are not available");
        return;
    }
    let directory = tempfile::tempdir().expect("tempdir");
    let source = directory.path().join("Synthetic sync.wav");
    write_synthetic_wav(&source);
    let importer = AudioImporter::new(directory.path().join("appdata"));
    let db = Database::open_in_memory().expect("open db");
    db.with_conn(|conn| {
        conn.execute(
            "CREATE TRIGGER reject_meeting BEFORE INSERT ON meetings
             BEGIN SELECT RAISE(ABORT, 'synthetic insert failure'); END;",
            [],
        )?;
        Ok(())
    })
    .expect("trigger");

    let error = service::import_meeting(&db, &importer, &source, AT).expect_err("must fail");
    assert_eq!(error.code, UiErrorCode::DatabaseError);
    assert!(service::list_meetings(&db).expect("list").is_empty());

    let entries = fs::read_dir(importer.audio_dir())
        .map(|entries| entries.count())
        .unwrap_or(0);
    assert_eq!(entries, 0, "a failed import must remove its WAV");
}

#[test]
fn import_errors_are_mapped_and_leave_no_rows() {
    let directory = tempfile::tempdir().expect("tempdir");
    let importer = AudioImporter::new(directory.path().join("appdata"));
    let db = Database::open_in_memory().expect("open db");

    let error = service::import_meeting(&db, &importer, &directory.path().join("missing.wav"), AT)
        .expect_err("missing source");
    assert_eq!(error.code, UiErrorCode::SourceNotFound);

    let error = service::import_meeting(&db, &importer, directory.path(), AT)
        .expect_err("directory source");
    assert_eq!(error.code, UiErrorCode::SourceNotFile);

    let empty = directory.path().join("empty.wav");
    fs::File::create(&empty).expect("empty");
    let error = service::import_meeting(&db, &importer, &empty, AT).expect_err("empty source");
    assert_eq!(error.code, UiErrorCode::SourceEmpty);

    assert!(service::list_meetings(&db).expect("list").is_empty());
}

#[test]
fn import_cleans_up_after_a_post_import_failure() {
    if !tools_available() {
        eprintln!("skipping ffmpeg integration test: tools are not available");
        return;
    }
    let directory = tempfile::tempdir().expect("tempdir");
    let source = directory.path().join("Synthetic sync.wav");
    write_synthetic_wav(&source);
    let importer = AudioImporter::new(directory.path().join("appdata"));
    let db = Database::open_in_memory().expect("open db");
    db.with_conn(|conn| SettingsRepo::set_retention_mode(conn, "days"))
        .expect("days mode");

    let error = service::import_meeting(&db, &importer, &source, "not-a-timestamp")
        .expect_err("invalid now");
    assert_eq!(error.code, UiErrorCode::InternalError);
    assert!(service::list_meetings(&db).expect("list").is_empty());
    let entries = fs::read_dir(importer.audio_dir())
        .map(|entries| entries.count())
        .unwrap_or(0);
    assert_eq!(entries, 0);
}

// ---------------------------------------------------------------------------
// List and detail
// ---------------------------------------------------------------------------

#[test]
fn list_meetings_orders_by_started_at_and_reports_latest_job() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(
        &db,
        new_meeting(
            "meeting_01",
            "2026-12-05T00:00:00Z",
            MeetingStatus::Imported,
            Some("synthetic/audio.wav"),
        ),
    );
    create_meeting(
        &db,
        new_meeting(
            "meeting_02",
            "2026-12-05T01:00:00Z",
            MeetingStatus::Failed,
            None,
        ),
    );
    create_meeting(
        &db,
        new_meeting(
            "meeting_03",
            "2026-12-05T02:00:00Z",
            MeetingStatus::Processing,
            None,
        ),
    );

    let finished = create_job(&db, "meeting_01", JobStatus::Done, 1, None);
    db.with_conn(|conn| {
        JobsRepo::update(
            conn,
            finished.id,
            &JobUpdate {
                status: JobStatus::Done,
                progress: 1.0,
                error: None,
                attempts: 1,
                next_retry_at: None,
                updated_at: AT.to_string(),
            },
        )
    })
    .expect("finish");
    create_job(&db, "meeting_01", JobStatus::Failed, 2, Some(LATER));
    create_job(&db, "meeting_02", JobStatus::Failed, 3, None);
    create_job(&db, "meeting_03", JobStatus::Running, 1, None);

    let items = service::list_meetings(&db).expect("list");
    let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, vec!["meeting_03", "meeting_02", "meeting_01"]);

    assert!(!items[0].audio_available);
    let job = items[0].job.as_ref().expect("job");
    assert!(job.active);
    assert_eq!(job.status, JobStatus::Running);

    assert!(!items[1].job.as_ref().expect("job").active);
    let job = items[2].job.as_ref().expect("latest job");
    assert_eq!(job.attempts, 2);
    assert_eq!(job.next_retry_at.as_deref(), Some(LATER));
    assert!(job.active);
    assert!(items[2].audio_available);
}

#[test]
fn job_view_serializes_created_and_updated_timestamps_safely() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Imported, None));

    let detail =
        service::start_meeting(&db, MEETING, AT, runtime(true, true)).expect("start meeting");
    let pending = detail.job.expect("pending job");
    assert_eq!(pending.created_at, AT);
    assert!(pending.updated_at.is_none());

    let serialized = serde_json::to_value(&pending).expect("serialize pending");
    assert_eq!(serialized["createdAt"], json!(AT));
    assert!(serialized["updatedAt"].is_null());
    assert!(serialized.get("audioPath").is_none());
    assert!(serialized.get("meetingId").is_none());

    let claimed = queue::claim_next(&db, LATER, queue::RetryPolicy::default())
        .expect("claim")
        .expect("claimed job");
    assert_eq!(claimed.created_at, AT);
    assert_eq!(claimed.updated_at.as_deref(), Some(LATER));

    let detail = service::meeting_detail(&db, MEETING).expect("detail");
    let running = detail.job.expect("running job");
    let serialized = serde_json::to_value(&running).expect("serialize running");
    assert_eq!(serialized["createdAt"], json!(AT));
    assert_eq!(serialized["updatedAt"], json!(LATER));
    assert!(serialized.get("audioPath").is_none());
    assert!(serialized.get("meetingId").is_none());
}

#[test]
fn meeting_detail_resolves_people_and_keeps_unknown_speakers() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));

    db.with_conn(|conn| {
        let person = PeopleRepo::create(
            conn,
            &NewPerson {
                display_name: Some("Person A".to_string()),
                aliases: Vec::new(),
                notes: None,
                color: Some("#112233".to_string()),
                created_at: AT.to_string(),
            },
        )?;
        let known = MeetingSpeakersRepo::create(conn, &cluster("SPK_00", vec![1.0, 0.0]))?;
        MeetingSpeakersRepo::create(conn, &cluster("SPK_01", vec![0.0, 1.0]))?;
        MeetingSpeakersRepo::update_link(
            conn,
            &known.id,
            &SpeakerLinkUpdate {
                profile_id: None,
                person_id: Some(person.id.clone()),
                confidence: Some(0.9),
                runner_up: None,
                margin: None,
                candidates: Vec::new(),
                status: SpeakerStatus::Confirmed,
                link_source: Some(LinkSource::User),
                updated_at: AT.to_string(),
            },
            &SpeakerLinkEventDraft {
                at: AT.to_string(),
                action: HistoryAction::Match,
                actor: HistoryActor::User,
                meeting_speaker_id: Some(known.id.clone()),
                person_id: Some(person.id.clone()),
                payload: json!({ "synthetic": true }),
            },
        )?;
        SegmentsRepo::replace_for_meeting(
            conn,
            MEETING,
            &[
                segment("SPK_00", "Synthetic hello"),
                segment("SPK_01", "Synthetic bye"),
            ],
        )?;
        Ok(())
    })
    .expect("detail fixture");

    let detail = service::meeting_detail(&db, MEETING).expect("detail");
    assert_eq!(detail.meeting.status, MeetingStatus::Ready);
    assert_eq!(detail.speakers.len(), 2);
    let known = detail
        .speakers
        .iter()
        .find(|speaker| speaker.local_label == "SPK_00")
        .expect("known speaker");
    assert_eq!(known.name.as_deref(), Some("Person A"));
    assert!(known.person_id.is_some());
    assert_eq!(known.color.as_deref(), Some("#112233"));
    let unknown = detail
        .speakers
        .iter()
        .find(|speaker| speaker.local_label == "SPK_01")
        .expect("unknown speaker");
    assert!(unknown.person_id.is_none());
    assert!(unknown.name.is_none());

    assert_eq!(detail.segments.len(), 2);
    assert_eq!(detail.segments[0].speaker_name.as_deref(), Some("Person A"));
    assert!(detail.segments[1].speaker_name.is_none());

    let serialized = serde_json::to_value(&detail).expect("serialize");
    let text = serialized.to_string();
    assert!(!text.contains("embedding"));
    assert!(!text.contains("words"));
    assert!(!text.contains("audioPath"));
    assert!(!text.contains("audio_path"));
}

#[test]
fn meeting_detail_returns_not_found_for_unknown_meeting() {
    let db = Database::open_in_memory().expect("open db");
    let error = service::meeting_detail(&db, MEETING).expect_err("missing");
    assert_eq!(error.code, UiErrorCode::MeetingNotFound);

    let error = service::meeting_detail(&db, "bad id").expect_err("invalid");
    assert_eq!(error.code, UiErrorCode::InvalidMeetingId);
}

fn cluster(label: &str, embedding: Vec<f32>) -> NewMeetingSpeaker {
    NewMeetingSpeaker {
        meeting_id: MEETING.to_string(),
        local_label: label.to_string(),
        turns: vec![TimeRange {
            start_ms: 0,
            end_ms: 1_000,
        }],
        speech_ms: 1_000,
        samples: 1,
        embedding,
        model: "synthetic".to_string(),
        model_version: "1".to_string(),
        quality: 0.9,
        created_at: AT.to_string(),
        exclusive_turns: Vec::new(),
        active_turns: Vec::new(),
    }
}

fn segment(label: &str, text: &str) -> NewSegment {
    NewSegment {
        start_ms: 0,
        end_ms: 1_000,
        local_label: label.to_string(),
        text: text.to_string(),
        words: vec![Word {
            text: text.to_string(),
            start_ms: 0,
            end_ms: 1_000,
            confidence: None,
            speakers: Vec::new(),
        }],
        speakers: Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Audio source
// ---------------------------------------------------------------------------

#[test]
fn audio_source_is_built_from_the_validated_meeting_id() {
    let directory = tempfile::tempdir().expect("tempdir");
    let importer = AudioImporter::new(directory.path().join("appdata"));
    let db = Database::open_in_memory().expect("open db");
    create_meeting(
        &db,
        new_meeting(
            MEETING,
            AT,
            MeetingStatus::Ready,
            Some("outside/absolute.wav"),
        ),
    );
    fs::create_dir_all(importer.audio_dir()).expect("audio dir");
    let expected = importer.audio_dir().join(format!("{MEETING}.wav"));
    fs::write(&expected, b"synthetic").expect("write audio");

    let source = service::audio_source(&db, &importer, MEETING)
        .expect("source")
        .expect("path");
    assert_eq!(Path::new(&source), expected);

    fs::remove_file(&expected).expect("remove");
    assert!(
        service::audio_source(&db, &importer, MEETING)
            .expect("missing file")
            .is_none()
    );

    fs::write(&expected, b"synthetic").expect("rewrite");
    db.with_conn(|conn| MeetingsRepo::clear_audio_path(conn, MEETING))
        .expect("clear");
    assert!(
        service::audio_source(&db, &importer, MEETING)
            .expect("cleared")
            .is_none()
    );

    assert!(
        service::audio_source(&db, &importer, "meeting_missing")
            .expect("unknown")
            .is_none()
    );
    assert_eq!(
        service::audio_source(&db, &importer, "bad id")
            .expect_err("invalid")
            .code,
        UiErrorCode::InvalidMeetingId
    );
}

// ---------------------------------------------------------------------------
// Start and cancel
// ---------------------------------------------------------------------------

#[test]
fn start_requires_asr_and_diarizer_and_creates_one_pending_job() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Imported, None));

    let error =
        service::start_meeting(&db, MEETING, AT, runtime(false, false)).expect_err("missing asr");
    assert_eq!(error.code, UiErrorCode::AsrNotConfigured);
    let mut missing_model = runtime(false, false);
    missing_model.asr_error = Some("asr_model_missing".to_string());
    let error = service::start_meeting(&db, MEETING, AT, missing_model).expect_err("missing model");
    assert_eq!(error.code, UiErrorCode::AsrModelMissing);
    let error = service::start_meeting(&db, MEETING, AT, runtime(true, false))
        .expect_err("missing diarizer");
    assert_eq!(error.code, UiErrorCode::DiarizerNotConfigured);
    assert!(
        db.with_conn(|conn| JobsRepo::active_for_meeting(conn, MEETING))
            .expect("jobs")
            .is_none()
    );

    let detail = service::start_meeting(&db, MEETING, AT, runtime(true, true)).expect("start");
    let job = detail.job.expect("job");
    assert_eq!(job.status, JobStatus::Pending);
    assert!(job.active);

    let error =
        service::start_meeting(&db, MEETING, AT, runtime(true, true)).expect_err("duplicate");
    assert_eq!(error.code, UiErrorCode::JobAlreadyActive);

    let active = db
        .with_conn(|conn| JobsRepo::active_for_meeting(conn, MEETING))
        .expect("active")
        .expect("job");
    queue::cancel(&db, active.id, AT).expect("cancel");
    db.with_conn(|conn| MeetingsRepo::update_status(conn, MEETING, MeetingStatus::Ready))
        .expect("ready");
    let error = service::start_meeting(&db, MEETING, AT, runtime(true, true)).expect_err("ready");
    assert_eq!(error.code, UiErrorCode::MeetingNotStartable);

    db.with_conn(|conn| MeetingsRepo::update_status(conn, MEETING, MeetingStatus::Failed))
        .expect("failed");
    let detail = service::start_meeting(&db, MEETING, AT, runtime(true, true))
        .expect("retry failed meeting");
    assert_eq!(detail.job.expect("job").status, JobStatus::Pending);
}

#[test]
fn cancel_stops_pending_and_running_jobs() {
    for running in [false, true] {
        let db = Database::open_in_memory().expect("open db");
        create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Imported, None));
        queue::enqueue(&db, MEETING, AT).expect("enqueue");
        if running {
            queue::claim_next(&db, AT, queue::RetryPolicy::default())
                .expect("claim")
                .expect("job");
        }

        let detail = service::cancel_meeting(&db, MEETING, AT).expect("cancel");
        assert_eq!(detail.meeting.status, MeetingStatus::Imported);
        let job = detail.job.expect("job");
        assert_eq!(job.status, JobStatus::Cancelled);
        assert!(!job.active);

        let error = service::cancel_meeting(&db, MEETING, AT).expect_err("not cancellable");
        assert_eq!(error.code, UiErrorCode::JobNotCancellable);
    }
}

#[test]
fn start_and_cancel_reject_invalid_ids() {
    let db = Database::open_in_memory().expect("open db");
    assert_eq!(
        service::start_meeting(&db, "bad id", AT, runtime(true, true))
            .expect_err("invalid")
            .code,
        UiErrorCode::InvalidMeetingId
    );
    assert_eq!(
        service::cancel_meeting(&db, "bad id", AT)
            .expect_err("invalid")
            .code,
        UiErrorCode::InvalidMeetingId
    );
}

// ---------------------------------------------------------------------------
// Runtime status and errors
// ---------------------------------------------------------------------------

#[test]
fn runtime_status_has_no_secrets_or_paths() {
    let db = Database::open_in_memory().expect("open db");
    let env = EnvSettings::default();
    let secrets = MemorySecretStore::new();
    let paths = crate::AppPaths {
        app_data: std::path::PathBuf::from("unused-test-dir"),
        resource: None,
    };
    let settings = AppSettings::fallback();
    let models = model_catalog::resolve(None, &env, &paths.app_data, None);
    let runtime = Runtime::build(&settings, &models, &secrets, &env, &paths.app_data);

    let status = service::runtime_status(&db, &runtime, &secrets, &paths, &env).expect("status");
    assert!(!status.asr_configured);
    assert!(!status.diarizer_configured);
    assert_eq!(status.audio_retention_days, 7);
    assert_eq!(status.app_version, env!("CARGO_PKG_VERSION"));

    let serialized = serde_json::to_value(&status).expect("serialize");
    let text = serialized.to_string();
    assert!(!text.contains("http"));
    assert!(!text.contains("api"));
    assert!(!text.contains("path"));

    db.with_conn(|conn| SettingsRepo::set_audio_retention_days(conn, 0))
        .expect("setting");
    assert_eq!(
        service::runtime_status(&db, &runtime, &secrets, &paths, &env)
            .expect("status")
            .audio_retention_days,
        0
    );
}

#[test]
fn settings_view_exposes_the_url_but_never_the_key_or_paths() {
    let db = Database::open_in_memory().expect("open db");
    let env = EnvSettings::default();
    let secrets = MemorySecretStore::new();
    let paths = crate::AppPaths {
        app_data: std::path::PathBuf::from("unused-test-dir"),
        resource: None,
    };
    let settings = AppSettings::fallback();
    let models = model_catalog::resolve(None, &env, &paths.app_data, None);
    let runtime = Runtime::build(&settings, &models, &secrets, &env, &paths.app_data);

    service::save_asr_settings(
        &db,
        &runtime,
        &secrets,
        &env,
        &paths,
        AsrSettingsInput {
            provider: "openai-compatible".to_string(),
            base_url: Some("http://127.0.0.1:8000/v1".to_string()),
            model: Some("whisper-1".to_string()),
            language: Some("en".to_string()),
            api_key: Some("super-secret-key".to_string()),
            clear_api_key: false,
            consent: false,
        },
        AT,
    )
    .expect("save asr");

    let view = service::settings_view(&db, &runtime, &secrets, &paths, &env).expect("settings");
    assert_eq!(
        view.asr.base_url.as_deref(),
        Some("http://127.0.0.1:8000/v1")
    );
    assert!(view.asr.api_key_set);
    assert_eq!(view.asr.mode, AsrMode::Local);

    let text = serde_json::to_string(&view).expect("serialize");
    assert!(!text.contains("super-secret-key"));
    assert!(!text.contains("unused-test-dir"));
    assert!(!text.contains("api_key"));
    assert!(!text.contains(".onnx"));
    assert!(!text.contains("sha256"));
    assert!(view.models.segmentation.bundled);
    assert!(view.models.embedding.iter().any(|model| model.downloadable));
}

#[test]
fn model_download_errors_map_to_stable_codes() {
    use crate::settings::models_download::ModelDownloadError;

    for (error, code) in [
        (
            ModelDownloadError::AlreadyInstalled,
            UiErrorCode::ModelAlreadyInstalled,
        ),
        (
            ModelDownloadError::NotDownloadable,
            UiErrorCode::ModelNotDownloadable,
        ),
        (
            ModelDownloadError::InProgress,
            UiErrorCode::ModelDownloadInProgress,
        ),
        (
            ModelDownloadError::Cancelled,
            UiErrorCode::ModelDownloadCancelled,
        ),
        (
            ModelDownloadError::ChecksumMismatch,
            UiErrorCode::ModelChecksumMismatch,
        ),
        (ModelDownloadError::Failed, UiErrorCode::ModelDownloadFailed),
    ] {
        assert_eq!(UiError::from_model_download(error).code, code);
    }
}

#[test]
fn probe_errors_map_to_stable_codes() {
    use crate::asr::AsrError;

    assert_eq!(
        UiError::from_asr_probe(AsrError::ProbeUnauthorized).code,
        UiErrorCode::AsrProbeUnauthorized
    );
    assert_eq!(
        UiError::from_asr_probe(AsrError::ProbeUnsupported).code,
        UiErrorCode::AsrProbeUnsupported
    );
    assert_eq!(
        UiError::from_asr_probe(AsrError::Timeout).code,
        UiErrorCode::AsrProbeFailed
    );
    assert_eq!(
        UiError::from_asr_probe(AsrError::Status {
            status: 500,
            message: "server error".to_string(),
        })
        .code,
        UiErrorCode::AsrProbeFailed
    );
    assert_eq!(
        UiError::from_asr_probe(AsrError::invalid_config("bad url")).code,
        UiErrorCode::InvalidAsrConfig
    );
    assert_eq!(
        UiError::from_asr_probe(AsrError::InsecureScheme).code,
        UiErrorCode::InvalidAsrConfig
    );
}

#[tokio::test]
async fn probe_rejects_invalid_urls_without_touching_state() {
    let env = EnvSettings::default();
    let secrets = MemorySecretStore::new();
    let input = super::dto::AsrProbeInput {
        base_url: "http://asr.example.test/v1".to_string(),
        api_key: Some("super-secret-key".to_string()),
    };

    let error = service::probe_asr_models(&secrets, &env, input)
        .await
        .expect_err("insecure scheme");
    assert_eq!(error.code, UiErrorCode::InvalidAsrConfig);
    // The key was for the request only and was not persisted.
    assert_eq!(
        secrets
            .get(
                crate::settings::SECRET_SERVICE,
                crate::settings::ASR_API_KEY_ACCOUNT
            )
            .expect("read"),
        None
    );
}

#[test]
fn start_meeting_requires_remote_consent() {
    let db = Database::open_in_memory().expect("open db");
    db.with_conn(|conn| {
        MeetingsRepo::create(
            conn,
            &new_meeting(MEETING, AT, MeetingStatus::Imported, None),
        )?;
        Ok(())
    })
    .expect("meeting");
    let mut status = runtime(true, true);
    status.asr_mode = AsrMode::Remote;
    status.asr_consent_required = true;
    let error = service::start_meeting(&db, MEETING, AT, status).expect_err("consent");
    assert_eq!(error.code, UiErrorCode::AsrConsentRequired);
    assert!(
        db.with_conn(|conn| crate::db::jobs::JobsRepo::active_for_meeting(conn, MEETING))
            .expect("jobs")
            .is_none()
    );
}

#[test]
fn start_meeting_is_blocked_during_migration() {
    let db = Database::open_in_memory().expect("open db");
    db.with_conn(|conn| {
        MeetingsRepo::create(
            conn,
            &new_meeting(MEETING, AT, MeetingStatus::Imported, None),
        )?;
        Ok(())
    })
    .expect("meeting");
    let mut status = runtime(true, true);
    status.migrating = true;
    let error = service::start_meeting(&db, MEETING, AT, status).expect_err("busy");
    assert_eq!(error.code, UiErrorCode::MeetingBusy);
}

#[test]
fn model_migration_preview_rejects_unknown_models() {
    let db = Database::open_in_memory().expect("open db");
    let env = EnvSettings::default();
    let paths = crate::AppPaths {
        app_data: std::path::PathBuf::from("unused-test-dir"),
        resource: None,
    };
    let error =
        service::model_migration_preview(&db, &paths, &env, "not-a-model").expect_err("unknown");
    assert_eq!(error.code, UiErrorCode::ModelUnavailable);

    let error = service::model_migration_preview(&db, &paths, &env, "wespeaker-resnet34-lm")
        .expect_err("not installed");
    assert_eq!(error.code, UiErrorCode::ModelNotInstalled);
}

#[test]
fn ui_error_serializes_only_the_code() {
    let value = serde_json::to_value(UiError::new(UiErrorCode::SourceNotFound)).expect("serialize");
    assert_eq!(value, json!({ "code": "source_not_found" }));
    let text = value.to_string();
    assert!(!text.contains('/'));
    assert!(!text.contains("meeting"));
}

// ---------------------------------------------------------------------------
// Speaker review (TASK-016)
// ---------------------------------------------------------------------------

fn cluster_with_turns(
    label: &str,
    turns: Vec<TimeRange>,
    speech_ms: i64,
    quality: f64,
) -> NewMeetingSpeaker {
    NewMeetingSpeaker {
        meeting_id: MEETING.to_string(),
        local_label: label.to_string(),
        turns,
        speech_ms,
        samples: 4,
        embedding: vec![1.0, 0.0],
        model: "synthetic".to_string(),
        model_version: "1".to_string(),
        quality,
        created_at: AT.to_string(),
        exclusive_turns: Vec::new(),
        active_turns: Vec::new(),
    }
}

fn set_review(conn: &rusqlite::Connection, id: &str, candidates: Vec<DbCandidate>) {
    MeetingSpeakersRepo::update_link_in(
        conn,
        id,
        &SpeakerLinkUpdate {
            profile_id: None,
            person_id: None,
            confidence: Some(0.75),
            runner_up: Some(0.6),
            margin: Some(0.15),
            candidates,
            status: SpeakerStatus::NeedsReview,
            link_source: None,
            updated_at: AT.to_string(),
        },
        None,
    )
    .expect("review link");
}

fn confirm_cluster(
    conn: &rusqlite::Connection,
    id: &str,
    person_id: &str,
    profile_id: Option<&str>,
) {
    MeetingSpeakersRepo::update_link_in(
        conn,
        id,
        &SpeakerLinkUpdate {
            profile_id: profile_id.map(str::to_string),
            person_id: Some(person_id.to_string()),
            confidence: Some(0.9),
            runner_up: None,
            margin: None,
            candidates: Vec::new(),
            status: SpeakerStatus::Confirmed,
            link_source: Some(LinkSource::User),
            updated_at: AT.to_string(),
        },
        None,
    )
    .expect("confirm cluster");
}

#[test]
fn speaker_view_has_excerpt_candidates_and_deterministic_order() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));

    db.with_conn(|conn| {
        let person = PeopleRepo::create(
            conn,
            &NewPerson {
                display_name: Some("Person A".to_string()),
                aliases: Vec::new(),
                notes: None,
                color: Some("#112233".to_string()),
                created_at: AT.to_string(),
            },
        )?;
        // Created in reverse label order: the card must sort by first turn.
        let late = MeetingSpeakersRepo::create(
            conn,
            &cluster_with_turns(
                "SPK_01",
                vec![TimeRange {
                    start_ms: 5_000,
                    end_ms: 7_000,
                }],
                2_000,
                0.9,
            ),
        )?;
        let long = MeetingSpeakersRepo::create(
            conn,
            &cluster_with_turns(
                "SPK_00",
                vec![TimeRange {
                    start_ms: 0,
                    end_ms: 20_000,
                }],
                20_000,
                0.9,
            ),
        )?;
        set_review(
            conn,
            &long.id,
            vec![DbCandidate {
                person_id: person.id.clone(),
                profile_id: "vp_0001".to_string(),
                score: 0.91,
            }],
        );
        assert_eq!(late.local_label, "SPK_01");
        Ok(())
    })
    .expect("fixture");

    let detail = service::meeting_detail(&db, MEETING).expect("detail");
    assert_eq!(detail.speakers.len(), 2);
    assert_eq!(detail.speakers[0].local_label, "SPK_00");
    assert_eq!(detail.speakers[1].local_label, "SPK_01");
    let speaker = &detail.speakers[0];
    assert_eq!(speaker.status, SpeakerStatus::NeedsReview);
    let excerpt = speaker.excerpt.as_ref().expect("excerpt");
    assert_eq!(excerpt.start_ms, 6_000);
    assert_eq!(excerpt.end_ms, 14_000);
    assert_eq!(excerpt.end_ms - excerpt.start_ms, 8_000);
    assert!(excerpt.start_ms >= 0 && excerpt.end_ms <= 20_000);
    assert_eq!(speaker.candidates.len(), 1);
    assert_eq!(speaker.candidates[0].name.as_deref(), Some("Person A"));
    assert!((speaker.candidates[0].score - 0.91).abs() < 1e-9);
    assert_eq!(
        speaker.profile_eligibility,
        super::dto::ProfileEligibility::Eligible
    );
    assert_eq!(speaker.margin, Some(0.15));
    assert_eq!(speaker.quality, 0.9);
    assert_eq!(
        speaker.turns,
        vec![super::dto::TurnView {
            start_ms: 0,
            end_ms: 20_000,
        }]
    );

    let serialized = serde_json::to_value(&detail).expect("serialize");
    let text = serialized.to_string();
    assert!(!text.contains("embedding"));
    assert!(!text.contains("audio_path"));
    assert!(!text.contains("audioPath"));
    assert!(!text.contains("words"));
    assert!(text.contains("turns"));
    assert!(text.contains("startMs"));
}

#[test]
fn speaker_mutations_return_a_fresh_detail() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));

    let (person_id, cluster_id) = db
        .with_conn(|conn| {
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let profile = VoiceProfilesRepo::create(
                conn,
                &NewVoiceProfile {
                    person_id: person.id.clone(),
                    embedding: vec![1.0, 0.0],
                    model: "synthetic".to_string(),
                    model_version: "1".to_string(),
                    source_meeting_id: Some(MEETING.to_string()),
                    speech_ms: 130_000,
                    samples: 4,
                    quality: 0.9,
                    status: ProfileStatus::Active,
                    created_at: AT.to_string(),
                    rejected_at: None,
                },
            )?;
            let cluster = MeetingSpeakersRepo::create(conn, &cluster("SPK_00", vec![1.0, 0.0]))?;
            set_review(
                conn,
                &cluster.id,
                vec![DbCandidate {
                    person_id: person.id.clone(),
                    profile_id: profile.id,
                    score: 0.9,
                }],
            );
            Ok((person.id, cluster.id))
        })
        .expect("fixture");

    let detail = service::assign_speaker(&db, MEETING, "SPK_00", &person_id, AT).expect("assign");
    let speaker = &detail.speakers[0];
    assert_eq!(speaker.status, SpeakerStatus::Confirmed);
    assert_eq!(speaker.name.as_deref(), Some("Person A"));
    assert_eq!(speaker.id, cluster_id);
    assert!(speaker.profile_id.is_some());
    assert!(speaker.confidence.expect("confidence") > 0.99);
    assert!(speaker.candidates.is_empty());

    let renamed =
        service::rename_speaker_person(&db, MEETING, "SPK_00", "Person B", AT).expect("rename");
    assert_eq!(renamed.speakers[0].name.as_deref(), Some("Person B"));
    assert_eq!(renamed.speakers[0].status, SpeakerStatus::Confirmed);

    db.with_conn(|conn| {
        SettingsRepo::set_active_model(
            conn,
            Some(&EmbeddingModel {
                model: "synthetic".to_string(),
                version: "1".to_string(),
                dim: 2,
            }),
        )?;
        let second = MeetingSpeakersRepo::create(conn, &cluster("SPK_01", vec![0.0, 1.0]))?;
        set_review(conn, &second.id, Vec::new());
        let third = MeetingSpeakersRepo::create(conn, &cluster("SPK_02", vec![0.5, 0.5]))?;
        set_review(conn, &third.id, Vec::new());
        Ok(())
    })
    .expect("more clusters");

    let created = service::create_speaker_person(&db, MEETING, "SPK_01", Some("Person C"), AT)
        .expect("create");
    let created_speaker = created
        .speakers
        .iter()
        .find(|speaker| speaker.local_label == "SPK_01")
        .expect("new speaker");
    assert_eq!(created_speaker.status, SpeakerStatus::New);
    assert_eq!(created_speaker.name.as_deref(), Some("Person C"));
    assert!(created_speaker.profile_id.is_none());
    assert_eq!(
        created_speaker.profile_eligibility,
        super::dto::ProfileEligibility::SpeechTooShort
    );

    let unknown = service::mark_speaker_unknown(&db, MEETING, "SPK_02", AT).expect("unknown");
    let unknown_speaker = unknown
        .speakers
        .iter()
        .find(|speaker| speaker.local_label == "SPK_02")
        .expect("unknown speaker");
    assert_eq!(unknown_speaker.status, SpeakerStatus::Unknown);
    assert!(unknown_speaker.person_id.is_none());
    assert!(unknown_speaker.candidates.is_empty());
}

#[test]
fn speaker_search_and_errors_are_safe() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));
    let person = db
        .with_conn(|conn| {
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: vec!["Alpha".to_string()],
                    notes: None,
                    color: Some("#112233".to_string()),
                    created_at: AT.to_string(),
                },
            )?;
            VoiceProfilesRepo::create(
                conn,
                &NewVoiceProfile {
                    person_id: person.id.clone(),
                    embedding: vec![1.0, 0.0],
                    model: "synthetic".to_string(),
                    model_version: "1".to_string(),
                    source_meeting_id: Some(MEETING.to_string()),
                    speech_ms: 130_000,
                    samples: 4,
                    quality: 0.9,
                    status: ProfileStatus::Active,
                    created_at: AT.to_string(),
                    rejected_at: None,
                },
            )?;
            let cluster = MeetingSpeakersRepo::create(conn, &cluster("SPK_00", vec![1.0, 0.0]))?;
            set_review(conn, &cluster.id, Vec::new());
            Ok(person.id)
        })
        .expect("fixture");

    let matches = service::search_people(&db, MEETING, "SPK_00", "alpha").expect("search");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].person_id, person);
    assert_eq!(matches[0].name.as_deref(), Some("Person A"));
    assert_eq!(matches[0].color.as_deref(), Some("#112233"));
    assert!(matches[0].score > 0.99);

    let error =
        service::assign_speaker(&db, MEETING, "SPK_99", &person, AT).expect_err("missing speaker");
    assert_eq!(error.code, UiErrorCode::SpeakerNotFound);
    let error = service::assign_speaker(&db, MEETING, "SPK_00", "spk_9999", AT)
        .expect_err("missing person");
    assert_eq!(error.code, UiErrorCode::PersonNotFound);
    let error = service::rename_speaker_person(&db, MEETING, "SPK_00", "Person B", AT)
        .expect_err("not assignable");
    assert_eq!(error.code, UiErrorCode::SpeakerNotAssignable);
    let error =
        service::rename_speaker_person(&db, MEETING, "SPK_00", "  ", AT).expect_err("invalid name");
    assert_eq!(error.code, UiErrorCode::InvalidName);
}

#[test]
fn people_directory_commands_return_safe_dtos() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));
    let person_id = db
        .with_conn(|conn| {
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: vec!["Alpha".to_string()],
                    notes: Some("Synthetic note".to_string()),
                    color: Some("#112233".to_string()),
                    created_at: AT.to_string(),
                },
            )?;
            let profile = VoiceProfilesRepo::create(
                conn,
                &NewVoiceProfile {
                    person_id: person.id.clone(),
                    embedding: vec![1.0, 0.0],
                    model: "synthetic".to_string(),
                    model_version: "1".to_string(),
                    source_meeting_id: Some(MEETING.to_string()),
                    speech_ms: 60_000,
                    samples: 4,
                    quality: 0.9,
                    status: ProfileStatus::Active,
                    created_at: AT.to_string(),
                    rejected_at: None,
                },
            )?;
            let cluster = MeetingSpeakersRepo::create(
                conn,
                &cluster_with_turns(
                    "SPK_00",
                    vec![TimeRange {
                        start_ms: 0,
                        end_ms: 1_000,
                    }],
                    60_000,
                    0.9,
                ),
            )?;
            confirm_cluster(conn, &cluster.id, &person.id, Some(&profile.id));
            Ok(person.id)
        })
        .expect("fixture");

    let items = service::list_people(&db, "alpha").expect("search by alias");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, person_id);
    assert_eq!(items[0].name.as_deref(), Some("Person A"));
    assert_eq!(items[0].active_profiles, 1);
    assert_eq!(items[0].meetings, 1);

    let detail = service::get_person(&db, &person_id).expect("detail");
    assert_eq!(detail.profiles.len(), 1);
    assert_eq!(detail.profiles[0].speech_ms, 60_000);
    assert_eq!(
        detail.profiles[0].source_meeting_title.as_deref(),
        Some("Synthetic meeting_01")
    );
    assert_eq!(detail.meetings.len(), 1);
    assert_eq!(detail.meetings[0].clusters.len(), 1);

    let updated = service::update_person(
        &db,
        &person_id,
        super::dto::PersonUpdateInput {
            name: Some("Person B".to_string()),
            aliases: vec!["Beta".to_string()],
            notes: None,
            color: Some("#abcdef".to_string()),
            name_scope: None,
        },
        LATER,
    )
    .expect("update");
    assert_eq!(updated.person.name.as_deref(), Some("Person B"));
    assert_eq!(updated.person.aliases, vec!["Beta".to_string()]);
    assert_eq!(updated.person.color.as_deref(), Some("#ABCDEF"));

    let serialized = serde_json::to_string(&updated).expect("serialize");
    assert!(!serialized.contains("embedding"));
    assert!(!serialized.contains("audioPath"));
    assert!(!serialized.contains("audio_path"));
    assert!(!serialized.contains("words"));
    assert!(!serialized.contains("sqlite"));

    let error = service::update_person(
        &db,
        &person_id,
        super::dto::PersonUpdateInput {
            name: None,
            aliases: vec!["".to_string()],
            notes: None,
            color: None,
            name_scope: None,
        },
        LATER,
    )
    .expect_err("invalid alias");
    assert_eq!(error.code, UiErrorCode::InvalidAlias);

    let (_directory, importer) = test_audio();
    service::delete_person(&db, &importer, &person_id, LATER).expect("delete");
    assert!(service::list_people(&db, "").expect("list").is_empty());
    assert_eq!(
        service::get_person(&db, &person_id)
            .expect_err("deleted")
            .code,
        UiErrorCode::PersonUnavailable
    );
    assert_eq!(
        service::get_person(&db, "bad").expect_err("invalid").code,
        UiErrorCode::PersonNotFound
    );
}

#[test]
fn merge_people_service_returns_the_target_card() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));
    let (source_id, target_id) = db
        .with_conn(|conn| {
            let source = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: vec!["Alpha".to_string()],
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let target = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person B".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let cluster = MeetingSpeakersRepo::create(
                conn,
                &cluster_with_turns(
                    "SPK_00",
                    vec![TimeRange {
                        start_ms: 0,
                        end_ms: 1_000,
                    }],
                    60_000,
                    0.9,
                ),
            )?;
            confirm_cluster(conn, &cluster.id, &source.id, None);
            Ok((source.id, target.id))
        })
        .expect("fixture");

    let (_directory, importer) = test_audio();
    let result =
        service::merge_people(&db, &importer, &source_id, &target_id, LATER).expect("merge");
    assert_eq!(result.person.person.id, target_id);
    assert_eq!(result.moved_clusters, 1);
    assert_eq!(result.adopted_name.as_deref(), Some("Person A"));
    assert_eq!(
        result.person.person.aliases,
        vec!["Person A".to_string(), "Alpha".to_string()]
    );
    assert_eq!(
        service::get_person(&db, &source_id)
            .expect_err("merged source")
            .code,
        UiErrorCode::PersonUnavailable
    );
    assert_eq!(
        service::merge_people(&db, &importer, &target_id, &target_id, LATER)
            .expect_err("same")
            .code,
        UiErrorCode::SamePerson
    );
}

#[test]
fn profile_add_status_and_command_follow_gates() {
    use super::dto::ProfileAddStatus;

    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));
    db.with_conn(|conn| {
        SettingsRepo::set_active_model(
            conn,
            Some(&EmbeddingModel {
                model: "synthetic".to_string(),
                version: "1".to_string(),
                dim: 2,
            }),
        )
    })
    .expect("active model");

    let (person_a, _cluster_a) = db
        .with_conn(|conn| {
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let cluster = MeetingSpeakersRepo::create(
                conn,
                &cluster_with_turns(
                    "SPK_00",
                    vec![TimeRange {
                        start_ms: 0,
                        end_ms: 60_000,
                    }],
                    60_000,
                    0.9,
                ),
            )?;
            confirm_cluster(conn, &cluster.id, &person.id, None);
            Ok((person.id, cluster.id))
        })
        .expect("eligible");

    let detail = service::meeting_detail(&db, MEETING).expect("detail");
    assert_eq!(detail.speakers[0].profile_add, ProfileAddStatus::Available);

    let result = service::add_speaker_profile(&db, MEETING, "SPK_00", LATER).expect("add");
    assert!(result.active);
    assert!(result.archived_profile_id.is_none());
    assert_eq!(
        result.detail.speakers[0].profile_add,
        ProfileAddStatus::Recorded
    );
    let serialized = serde_json::to_string(&result).expect("serialize");
    assert!(!serialized.contains("embedding"));
    assert!(!serialized.contains("audio_path"));
    assert!(!serialized.contains("audioPath"));
    assert_eq!(
        service::add_speaker_profile(&db, MEETING, "SPK_00", LATER)
            .expect_err("duplicate")
            .code,
        UiErrorCode::ProfileAlreadyRecorded
    );

    // Similarity high: an existing active profile recognizes the cluster.
    db.with_conn(|conn| {
        VoiceProfilesRepo::create(
            conn,
            &NewVoiceProfile {
                person_id: person_a.clone(),
                embedding: vec![1.0, 0.0],
                model: "synthetic".to_string(),
                model_version: "1".to_string(),
                source_meeting_id: Some(MEETING.to_string()),
                speech_ms: 120_000,
                samples: 8,
                quality: 0.9,
                status: ProfileStatus::Active,
                created_at: AT.to_string(),
                rejected_at: None,
            },
        )?;
        let cluster = MeetingSpeakersRepo::create(
            conn,
            &cluster_with_turns(
                "SPK_01",
                vec![TimeRange {
                    start_ms: 2_000,
                    end_ms: 3_000,
                }],
                60_000,
                0.9,
            ),
        )?;
        confirm_cluster(conn, &cluster.id, &person_a, None);
        Ok(())
    })
    .expect("similarity fixture");

    let detail = service::meeting_detail(&db, MEETING).expect("detail");
    let similar = detail
        .speakers
        .iter()
        .find(|speaker| speaker.local_label == "SPK_01")
        .expect("speaker");
    assert_eq!(similar.profile_add, ProfileAddStatus::SimilarityHigh);

    // Short speech and model mismatch.
    db.with_conn(|conn| {
        let person = PeopleRepo::create(
            conn,
            &NewPerson {
                display_name: Some("Person B".to_string()),
                aliases: Vec::new(),
                notes: None,
                color: None,
                created_at: AT.to_string(),
            },
        )?;
        let short = MeetingSpeakersRepo::create(
            conn,
            &cluster_with_turns(
                "SPK_02",
                vec![TimeRange {
                    start_ms: 4_000,
                    end_ms: 5_000,
                }],
                1_000,
                0.9,
            ),
        )?;
        confirm_cluster(conn, &short.id, &person.id, None);
        Ok(())
    })
    .expect("short fixture");

    let detail = service::meeting_detail(&db, MEETING).expect("detail");
    let short = detail
        .speakers
        .iter()
        .find(|speaker| speaker.local_label == "SPK_02")
        .expect("speaker");
    assert_eq!(short.profile_add, ProfileAddStatus::SpeechTooShort);

    db.with_conn(|conn| {
        SettingsRepo::set_active_model(
            conn,
            Some(&EmbeddingModel {
                model: "other-model".to_string(),
                version: "2".to_string(),
                dim: 2,
            }),
        )
    })
    .expect("other model");
    let detail = service::meeting_detail(&db, MEETING).expect("detail");
    for speaker in &detail.speakers {
        let expected = if speaker.local_label == "SPK_00" {
            ProfileAddStatus::Recorded
        } else {
            ProfileAddStatus::ModelMismatch
        };
        assert_eq!(speaker.profile_add, expected);
    }
}

#[test]
fn merge_speakers_returns_a_safe_detail_and_relabels_segments() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));
    db.with_conn(|conn| {
        MeetingSpeakersRepo::create(
            conn,
            &cluster_with_turns(
                "SPK_00",
                vec![TimeRange {
                    start_ms: 0,
                    end_ms: 10_000,
                }],
                10_000,
                0.9,
            ),
        )?;
        MeetingSpeakersRepo::create(
            conn,
            &cluster_with_turns(
                "SPK_01",
                vec![TimeRange {
                    start_ms: 10_000,
                    end_ms: 20_000,
                }],
                10_000,
                0.8,
            ),
        )?;
        SegmentsRepo::replace_for_meeting(
            conn,
            MEETING,
            &[
                NewSegment {
                    start_ms: 0,
                    end_ms: 10_000,
                    local_label: "SPK_00".to_string(),
                    text: "first".to_string(),
                    words: Vec::new(),
                    speakers: Vec::new(),
                },
                NewSegment {
                    start_ms: 10_000,
                    end_ms: 20_000,
                    local_label: "SPK_01".to_string(),
                    text: "second".to_string(),
                    words: Vec::new(),
                    speakers: Vec::new(),
                },
            ],
        )
    })
    .expect("fixture");

    let (_directory, importer) = test_audio();
    let result = service::merge_speakers(
        &db,
        &importer,
        MEETING,
        &["SPK_00".to_string(), "SPK_01".to_string()],
        LATER,
    )
    .expect("merge");
    assert_eq!(result.local_labels, vec!["SPK_02".to_string()]);
    assert_eq!(result.detail.speakers.len(), 3);
    assert_eq!(result.detail.segments.len(), 2);
    assert!(
        result
            .detail
            .segments
            .iter()
            .all(|segment| segment.local_label == "SPK_02")
    );

    let serialized = serde_json::to_value(&result).expect("serialize");
    let text = serialized.to_string();
    assert!(text.contains("localLabels"));
    assert!(!text.contains("embedding"));
    assert!(!text.contains("audioPath"));
    assert!(!text.contains("audio_path"));
}

#[test]
fn unmatch_speaker_keeps_the_person_and_profile() {
    let (_directory, importer) = test_audio();
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));
    db.with_conn(|conn| {
        let person = PeopleRepo::create(
            conn,
            &NewPerson {
                display_name: Some("Person A".to_string()),
                aliases: Vec::new(),
                notes: None,
                color: None,
                created_at: AT.to_string(),
            },
        )?;
        let profile = VoiceProfilesRepo::create(
            conn,
            &NewVoiceProfile {
                person_id: person.id.clone(),
                embedding: vec![1.0, 0.0],
                model: "synthetic".to_string(),
                model_version: "1".to_string(),
                source_meeting_id: None,
                speech_ms: 60_000,
                samples: 2,
                quality: 0.9,
                status: ProfileStatus::Active,
                created_at: AT.to_string(),
                rejected_at: None,
            },
        )?;
        let cluster = MeetingSpeakersRepo::create(
            conn,
            &cluster_with_turns(
                "SPK_00",
                vec![TimeRange {
                    start_ms: 0,
                    end_ms: 10_000,
                }],
                10_000,
                0.9,
            ),
        )?;
        MeetingSpeakersRepo::update_link_in(
            conn,
            &cluster.id,
            &SpeakerLinkUpdate {
                profile_id: Some(profile.id),
                person_id: Some(person.id),
                confidence: Some(0.9),
                runner_up: None,
                margin: None,
                candidates: Vec::new(),
                status: SpeakerStatus::Auto,
                link_source: Some(LinkSource::Auto),
                updated_at: AT.to_string(),
            },
            None,
        )?;
        Ok(())
    })
    .expect("fixture");

    let detail =
        service::unmatch_speaker(&db, &importer, MEETING, "SPK_00", LATER).expect("unmatch");
    assert_eq!(detail.speakers[0].status, SpeakerStatus::Rejected);
    assert!(detail.speakers[0].person_id.is_none());
    db.with_conn(|conn| {
        assert_eq!(PeopleRepo::list(conn, false)?.len(), 1);
        assert_eq!(VoiceProfilesRepo::list_all(conn)?.len(), 1);
        Ok(())
    })
    .expect("people kept");
}

#[test]
fn split_speaker_explains_missing_audio_and_diarizer() {
    let directory = tempfile::tempdir().expect("tempdir");
    let importer = AudioImporter::new(directory.path().join("appdata"));
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));
    db.with_conn(|conn| {
        MeetingSpeakersRepo::create(
            conn,
            &cluster_with_turns(
                "SPK_00",
                vec![
                    TimeRange {
                        start_ms: 0,
                        end_ms: 10_000,
                    },
                    TimeRange {
                        start_ms: 10_000,
                        end_ms: 20_000,
                    },
                ],
                20_000,
                0.9,
            ),
        )?;
        Ok(())
    })
    .expect("cluster");
    let ranges = [
        super::dto::TimeRangeInput {
            start_ms: 0,
            end_ms: 10_000,
        },
        super::dto::TimeRangeInput {
            start_ms: 10_000,
            end_ms: 20_000,
        },
    ];

    let error = service::split_speaker(&db, &importer, None, MEETING, "SPK_00", &ranges, LATER)
        .expect_err("audio reference missing");
    assert_eq!(error.code, UiErrorCode::SplitAudioUnavailable);

    db.with_conn(|conn| {
        MeetingsRepo::get(conn, MEETING)?.expect("meeting");
        conn.execute(
            "UPDATE meetings SET audio_path = ?1 WHERE id = ?2",
            rusqlite::params!["synthetic/meeting_01.wav", MEETING],
        )?;
        Ok(())
    })
    .expect("audio path");
    fs::create_dir_all(importer.audio_dir()).expect("audio dir");
    fs::write(
        importer.audio_dir().join(format!("{MEETING}.wav")),
        b"synthetic",
    )
    .expect("wav");

    let error = service::split_speaker(&db, &importer, None, MEETING, "SPK_00", &ranges, LATER)
        .expect_err("diarizer missing");
    assert_eq!(error.code, UiErrorCode::DiarizerNotConfigured);
}

#[test]
fn identity_errors_map_to_stable_ui_codes() {
    use crate::identity::IdentityError;

    for (error, expected) in [
        (IdentityError::ClusterNotFound, UiErrorCode::SpeakerNotFound),
        (
            IdentityError::ClusterNotAssignable,
            UiErrorCode::SpeakerNotAssignable,
        ),
        (IdentityError::PersonNotFound, UiErrorCode::PersonNotFound),
        (
            IdentityError::PersonUnavailable,
            UiErrorCode::PersonUnavailable,
        ),
        (
            IdentityError::ProfileUnavailable,
            UiErrorCode::VoiceProfileMissing,
        ),
        (IdentityError::InvalidName, UiErrorCode::InvalidName),
        (IdentityError::InvalidAlias, UiErrorCode::InvalidAlias),
        (IdentityError::InvalidColor, UiErrorCode::InvalidColor),
        (IdentityError::InvalidNotes, UiErrorCode::InvalidNotes),
        (IdentityError::SamePerson, UiErrorCode::SamePerson),
        (
            IdentityError::ProfileAlreadyRecorded,
            UiErrorCode::ProfileAlreadyRecorded,
        ),
        (
            IdentityError::ProfileNotEligible,
            UiErrorCode::ProfileNotEligible,
        ),
        (
            IdentityError::ActiveModelMissing,
            UiErrorCode::IdentityNotReady,
        ),
        (IdentityError::MeetingBusy, UiErrorCode::MeetingBusy),
        (
            IdentityError::ClusterNotMergeable,
            UiErrorCode::SpeakerNotMergeable,
        ),
        (
            IdentityError::TurnsOverlap,
            UiErrorCode::SpeakerTurnsOverlap,
        ),
        (
            IdentityError::InvalidSplitRanges,
            UiErrorCode::InvalidSplitRanges,
        ),
        (
            IdentityError::SpeakerNotLinked,
            UiErrorCode::SpeakerNotLinked,
        ),
        (IdentityError::SpeakerChanged, UiErrorCode::SpeakerChanged),
        (IdentityError::ModelMismatch, UiErrorCode::ModelMismatch),
        (IdentityError::MeetingNotFound, UiErrorCode::InternalError),
    ] {
        assert_eq!(UiError::from_identity(error).code, expected);
    }
}

// ---------------------------------------------------------------------------
// Export (TASK-019)
// ---------------------------------------------------------------------------

fn export_db(status: MeetingStatus) -> Database {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, status, None));
    db.with_conn(|conn| {
        MeetingSpeakersRepo::create_in(conn, &cluster("SPK_00", vec![1.0, 0.0]))?;
        SegmentsRepo::replace_for_meeting(conn, MEETING, &[segment("SPK_00", "Synthetic line.")])
    })
    .expect("export fixture");
    db
}

#[test]
fn export_meeting_writes_both_files_for_a_ready_meeting() {
    let directory = tempfile::tempdir().expect("tempdir");
    let db = export_db(MeetingStatus::Ready);

    let result = service::export_meeting(&db, MEETING, directory.path(), "en", AT).expect("export");
    assert_eq!(result.json_file, "meeting_01.transcript.json");
    assert_eq!(result.markdown_file, "meeting_01.transcript.md");

    let json_text =
        std::fs::read_to_string(directory.path().join(&result.json_file)).expect("json");
    let parsed: serde_json::Value = serde_json::from_str(&json_text).expect("parse");
    assert_eq!(parsed["version"], 2);
    assert_eq!(parsed["meeting"]["id"], MEETING);
    assert!(parsed.get("audio_path").is_none());
    assert!(parsed.get("embedding").is_none());

    let markdown =
        std::fs::read_to_string(directory.path().join(&result.markdown_file)).expect("markdown");
    assert!(markdown.starts_with("# Synthetic meeting\\_01"));
    assert!(markdown.contains("[00:00:00] Unidentified speaker"));
    assert!(markdown.contains("Synthetic line."));

    let dto = serde_json::to_value(&result).expect("dto");
    assert_eq!(
        dto,
        json!({
            "jsonFile": "meeting_01.transcript.json",
            "markdownFile": "meeting_01.transcript.md",
        })
    );
}

#[test]
fn export_meeting_gates_on_status_and_active_jobs() {
    let directory = tempfile::tempdir().expect("tempdir");

    let imported = export_db(MeetingStatus::Imported);
    let error = service::export_meeting(&imported, MEETING, directory.path(), "en", AT)
        .expect_err("not ready");
    assert_eq!(error.code, UiErrorCode::MeetingNotReady);

    let ready = export_db(MeetingStatus::Ready);
    create_job(&ready, MEETING, JobStatus::Pending, 0, None);
    let error =
        service::export_meeting(&ready, MEETING, directory.path(), "en", AT).expect_err("busy");
    assert_eq!(error.code, UiErrorCode::MeetingBusy);

    let error = service::export_meeting(&ready, "bad id", directory.path(), "en", AT)
        .expect_err("invalid id");
    assert_eq!(error.code, UiErrorCode::InvalidMeetingId);

    let error = service::export_meeting(&ready, "meeting_99", directory.path(), "en", AT)
        .expect_err("missing");
    assert_eq!(error.code, UiErrorCode::MeetingNotFound);
}

#[test]
fn export_meeting_maps_directory_and_timestamp_errors() {
    let db = export_db(MeetingStatus::Ready);
    let directory = tempfile::tempdir().expect("tempdir");
    let file = directory.path().join("plain.txt");
    std::fs::write(&file, b"synthetic").expect("file");

    let error = service::export_meeting(&db, MEETING, &file, "en", AT).expect_err("directory");
    assert_eq!(error.code, UiErrorCode::ExportDirectoryInvalid);

    let error = service::export_meeting(&db, MEETING, directory.path(), "en", "not-a-time")
        .expect_err("timestamp");
    assert_eq!(error.code, UiErrorCode::ExportInconsistent);
}

#[test]
fn export_error_codes_are_stable() {
    use crate::export::{AutoExportError, ExportError};

    for (error, code) in [
        (ExportError::MeetingNotReady, UiErrorCode::MeetingNotReady),
        (
            ExportError::InvalidDirectory,
            UiErrorCode::ExportDirectoryInvalid,
        ),
        (ExportError::WriteFailed, UiErrorCode::ExportWriteFailed),
        (
            ExportError::Inconsistent("synthetic"),
            UiErrorCode::ExportInconsistent,
        ),
        (ExportError::MeetingBusy, UiErrorCode::MeetingBusy),
        (ExportError::MeetingNotFound, UiErrorCode::MeetingNotFound),
    ] {
        assert_eq!(UiError::from(error).code, code);
    }
    for (error, code) in [
        (AutoExportError::DirMissing, UiErrorCode::ExportDirMissing),
        (
            AutoExportError::DirUnwritable,
            UiErrorCode::ExportDirUnwritable,
        ),
        (AutoExportError::Failed, UiErrorCode::ExportFailed),
    ] {
        assert_eq!(UiError::from(error).code, code);
    }
    let failure = crate::export::AutoExportFailure {
        meeting_id: MEETING.to_string(),
        code: AutoExportError::DirMissing.code().to_string(),
    };
    assert_eq!(
        serde_json::to_value(&failure).expect("event"),
        json!({
            "meetingId": "meeting_01",
            "code": "export_dir_missing",
        })
    );
}

fn save_auto_export(db: &Database, directory: &Path, auto: bool, locale: &str) {
    service::save_export_settings(
        db,
        crate::settings::ExportSettingsInput {
            dir: Some(directory.to_string_lossy().into_owned()),
            auto,
            locale: locale.to_string(),
        },
    )
    .expect("save export settings");
}

#[test]
fn export_settings_are_saved_validated_and_exposed() {
    let directory = tempfile::tempdir().expect("tempdir");
    let db = export_db(MeetingStatus::Ready);
    create_meeting(
        &db,
        new_meeting("meeting_02", AT, MeetingStatus::Imported, None),
    );

    service::save_export_settings(
        &db,
        crate::settings::ExportSettingsInput {
            dir: Some(format!(" {} ", directory.path().display())),
            auto: true,
            locale: "ru".to_string(),
        },
    )
    .expect("save");

    let stored = db
        .with_conn(|conn| SettingsRepo::export_settings(conn))
        .expect("read");
    assert_eq!(
        stored.directory.as_deref(),
        Some(
            directory
                .path()
                .canonicalize()
                .expect("canonical")
                .to_str()
                .expect("utf8")
        )
    );
    assert!(stored.auto);
    assert_eq!(stored.locale, "ru");

    let env = EnvSettings::default();
    let secrets = MemorySecretStore::new();
    let paths = crate::AppPaths {
        app_data: std::path::PathBuf::from("unused-test-dir"),
        resource: None,
    };
    let settings = AppSettings::fallback();
    let models = model_catalog::resolve(None, &env, &paths.app_data, None);
    let runtime = Runtime::build(&settings, &models, &secrets, &env, &paths.app_data);
    let view = service::settings_view(&db, &runtime, &secrets, &paths, &env).expect("view");
    assert_eq!(view.export.ready_count, 1);
    assert!(view.export.auto);
    assert_eq!(view.export.locale, "ru");
    assert!(view.export.dir_available);
    assert!(view.export.dir_error.is_none());

    // No folder means automatic export is off, even if the flag was sent.
    service::save_export_settings(
        &db,
        crate::settings::ExportSettingsInput {
            dir: None,
            auto: true,
            locale: "en".to_string(),
        },
    )
    .expect("clear folder");
    let stored = db
        .with_conn(|conn| SettingsRepo::export_settings(conn))
        .expect("read");
    assert!(stored.directory.is_none());
    assert!(!stored.auto);

    let error = service::save_export_settings(
        &db,
        crate::settings::ExportSettingsInput {
            dir: Some(directory.path().to_string_lossy().into_owned()),
            auto: false,
            locale: "de".to_string(),
        },
    )
    .expect_err("invalid locale");
    assert_eq!(error.code, UiErrorCode::InvalidExportSettings);

    let missing = directory.path().join("missing");
    let error = service::save_export_settings(
        &db,
        crate::settings::ExportSettingsInput {
            dir: Some(missing.to_string_lossy().into_owned()),
            auto: false,
            locale: "ru".to_string(),
        },
    )
    .expect_err("missing dir");
    assert_eq!(error.code, UiErrorCode::ExportDirMissing);
    assert!(
        !serde_json::to_string(&error)
            .expect("error")
            .contains(&missing.to_string_lossy().to_string())
    );
}

#[test]
fn auto_export_after_ready_writes_both_files_with_readable_names() {
    let directory = tempfile::tempdir().expect("tempdir");
    let db = export_db(MeetingStatus::Ready);
    save_auto_export(&db, directory.path(), true, "ru");

    let failure = crate::export::auto_export_failure_after_ready(&db, MEETING, LATER);
    assert!(failure.is_none());

    let markdown = directory
        .path()
        .join("2026-12-05 00-00 — Synthetic meeting_01 — meeting_01.md");
    let json_file = directory
        .path()
        .join("2026-12-05 00-00 — Synthetic meeting_01 — meeting_01.json");
    assert!(markdown.is_file());
    assert!(json_file.is_file());
    let markdown_text = fs::read_to_string(&markdown).expect("markdown");
    assert!(markdown_text.contains("Synthetic line."));
    let parsed: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&json_file).expect("json")).expect("parse");
    assert_eq!(parsed["version"], 2);
    assert_eq!(parsed["meeting"]["id"], MEETING);
}

#[test]
fn auto_export_is_skipped_when_disabled_or_without_folder() {
    let directory = tempfile::tempdir().expect("tempdir");
    let db = export_db(MeetingStatus::Ready);
    save_auto_export(&db, directory.path(), false, "en");
    assert!(crate::export::auto_export_if_enabled(&db, MEETING, LATER).is_none());
    assert_eq!(fs::read_dir(directory.path()).expect("dir").count(), 0);

    service::save_export_settings(
        &db,
        crate::settings::ExportSettingsInput {
            dir: None,
            auto: false,
            locale: "en".to_string(),
        },
    )
    .expect("clear");
    assert!(crate::export::auto_export_if_enabled(&db, MEETING, LATER).is_none());
}

#[test]
fn auto_export_refreshes_files_after_rename_and_merge() {
    let directory = tempfile::tempdir().expect("tempdir");
    let db = export_db(MeetingStatus::Ready);
    let (person_a, person_b) = db
        .with_conn(|conn| {
            let person_a = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let person_b = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person B".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let cluster =
                MeetingSpeakersRepo::get_by_label(conn, MEETING, "SPK_00")?.expect("cluster");
            confirm_cluster(conn, &cluster.id, &person_a.id, None);
            Ok((person_a.id, person_b.id))
        })
        .expect("people");
    save_auto_export(&db, directory.path(), true, "en");
    let markdown = directory
        .path()
        .join("2026-12-05 00-00 — Synthetic meeting_01 — meeting_01.md");

    crate::export::auto_export_failure_after_ready(&db, MEETING, AT);
    assert!(
        fs::read_to_string(&markdown)
            .expect("md")
            .contains("Person A")
    );

    let (_audio_dir, importer) = test_audio();
    let (_, failures) =
        service::merge_people_and_export(&db, &importer, &person_a, &person_b, LATER)
            .expect("merge");
    assert!(failures.is_empty());
    let after_merge = fs::read_to_string(&markdown).expect("md");
    assert!(after_merge.contains("Person B"));
    assert!(!after_merge.contains("Person A"));

    let (_, failures) = service::update_person_and_export(
        &db,
        &person_b,
        super::dto::PersonUpdateInput {
            name: Some("Person C".to_string()),
            aliases: Vec::new(),
            notes: None,
            color: None,
            name_scope: None,
        },
        LATER,
    )
    .expect("rename");
    assert!(failures.is_empty());
    let after_rename = fs::read_to_string(&markdown).expect("md");
    assert!(after_rename.contains("Person C"));
    assert!(!after_rename.contains("Person B"));
}

#[test]
fn export_all_ready_exports_every_ready_meeting_and_reports_errors() {
    let directory = tempfile::tempdir().expect("tempdir");
    let db = export_db(MeetingStatus::Ready);
    db.with_conn(|conn| {
        MeetingsRepo::create(
            conn,
            &new_meeting("meeting_02", LATER, MeetingStatus::Ready, None),
        )?;
        MeetingSpeakersRepo::create_in(
            conn,
            &NewMeetingSpeaker {
                meeting_id: "meeting_02".to_string(),
                ..cluster("SPK_00", vec![1.0, 0.0])
            },
        )?;
        SegmentsRepo::replace_for_meeting(
            conn,
            "meeting_02",
            &[NewSegment {
                start_ms: 0,
                end_ms: 1_000,
                local_label: "SPK_00".to_string(),
                text: "Second line.".to_string(),
                words: Vec::new(),
                speakers: Vec::new(),
            }],
        )
    })
    .expect("second meeting");

    let result = service::export_all_ready(&db, &directory.path().to_string_lossy(), "en", LATER)
        .expect("export all");
    assert_eq!(result.exported, 2);
    assert_eq!(result.failed, 0);
    assert!(result.error.is_none());
    assert_eq!(fs::read_dir(directory.path()).expect("dir").count(), 4);

    let missing = directory.path().join("missing");
    let result = service::export_all_ready(&db, &missing.to_string_lossy(), "en", LATER)
        .expect("missing directory summary");
    assert_eq!(result.exported, 0);
    assert_eq!(result.failed, 2);
    assert_eq!(result.error.as_deref(), Some("export_dir_missing"));

    let error = service::export_all_ready(&db, &directory.path().to_string_lossy(), "de", LATER)
        .expect_err("invalid locale");
    assert_eq!(error.code, UiErrorCode::InvalidExportSettings);
}

#[test]
fn moved_export_folder_keeps_processing_and_reports_safe_code() {
    let directory = tempfile::tempdir().expect("tempdir");
    let db = export_db(MeetingStatus::Ready);
    save_auto_export(&db, directory.path(), true, "en");
    let path = directory.path().to_path_buf();
    let canonical = path.canonicalize().expect("canonical");
    drop(directory);

    let failure =
        crate::export::auto_export_failure_after_ready(&db, MEETING, LATER).expect("failure");
    assert_eq!(failure.meeting_id, MEETING);
    assert_eq!(failure.code, "export_dir_missing");
    let serialized = serde_json::to_string(&failure).expect("serialize");
    assert!(!serialized.contains(&path.to_string_lossy().to_string()));
    assert!(serialized.contains("export_dir_missing"));

    let meeting = db
        .with_conn(|conn| MeetingsRepo::get(conn, MEETING))
        .expect("meeting")
        .expect("exists");
    assert_eq!(meeting.status, MeetingStatus::Ready);

    let error = service::retry_auto_export(&db, MEETING, LATER).expect_err("retry");
    assert_eq!(error.code, UiErrorCode::ExportDirMissing);

    let stored = db
        .with_conn(|conn| SettingsRepo::export_settings(conn))
        .expect("read");
    assert_eq!(
        stored.directory.as_deref(),
        Some(canonical.to_string_lossy().as_ref())
    );
}

#[test]
fn auto_export_refreshes_after_cluster_rename_and_visibility_change() {
    let directory = tempfile::tempdir().expect("tempdir");
    let db = export_db(MeetingStatus::Ready);
    let person_id = db
        .with_conn(|conn| {
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let cluster =
                MeetingSpeakersRepo::get_by_label(conn, MEETING, "SPK_00")?.expect("cluster");
            confirm_cluster(conn, &cluster.id, &person.id, None);
            Ok(person.id)
        })
        .expect("person");
    save_auto_export(&db, directory.path(), true, "en");
    let markdown = directory
        .path()
        .join("2026-12-05 00-00 — Synthetic meeting_01 — meeting_01.md");
    assert!(crate::export::auto_export_failure_after_ready(&db, MEETING, AT).is_none());
    assert!(
        fs::read_to_string(&markdown)
            .expect("md")
            .contains("Person A")
    );

    let (_, failures) =
        service::rename_speaker_person_and_export(&db, MEETING, "SPK_00", "Person B", LATER)
            .expect("rename speaker");
    assert!(failures.is_empty());
    let renamed = fs::read_to_string(&markdown).expect("md");
    assert!(renamed.contains("Person B"));
    assert!(!renamed.contains("Person A"));

    let (_, failures) = service::update_person_and_export(
        &db,
        &person_id,
        super::dto::PersonUpdateInput {
            name: Some("Person C".to_string()),
            aliases: Vec::new(),
            notes: None,
            color: None,
            name_scope: Some(super::dto::NameScopeInput::Future),
        },
        LATER,
    )
    .expect("hide name in past");
    assert!(failures.is_empty());
    let hidden = fs::read_to_string(&markdown).expect("md");
    assert!(!hidden.contains("Person B"));
    assert!(!hidden.contains("Person C"));

    let (_, failures) = service::update_person_and_export(
        &db,
        &person_id,
        super::dto::PersonUpdateInput {
            name: Some("Person C".to_string()),
            aliases: Vec::new(),
            notes: None,
            color: None,
            name_scope: Some(super::dto::NameScopeInput::All),
        },
        LATER,
    )
    .expect("show name");
    assert!(failures.is_empty());
    let shown = fs::read_to_string(&markdown).expect("md");
    assert!(shown.contains("Person C"));
}

#[test]
fn merge_speakers_and_export_recreates_files() {
    let directory = tempfile::tempdir().expect("tempdir");
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));
    db.with_conn(|conn| {
        MeetingSpeakersRepo::create(
            conn,
            &cluster_with_turns(
                "SPK_00",
                vec![TimeRange {
                    start_ms: 0,
                    end_ms: 10_000,
                }],
                10_000,
                0.9,
            ),
        )?;
        MeetingSpeakersRepo::create(
            conn,
            &cluster_with_turns(
                "SPK_01",
                vec![TimeRange {
                    start_ms: 10_000,
                    end_ms: 20_000,
                }],
                10_000,
                0.8,
            ),
        )?;
        SegmentsRepo::replace_for_meeting(
            conn,
            MEETING,
            &[
                NewSegment {
                    start_ms: 0,
                    end_ms: 10_000,
                    local_label: "SPK_00".to_string(),
                    text: "first".to_string(),
                    words: Vec::new(),
                    speakers: Vec::new(),
                },
                NewSegment {
                    start_ms: 10_000,
                    end_ms: 20_000,
                    local_label: "SPK_01".to_string(),
                    text: "second".to_string(),
                    words: Vec::new(),
                    speakers: Vec::new(),
                },
            ],
        )
    })
    .expect("fixture");
    save_auto_export(&db, directory.path(), true, "en");
    assert!(crate::export::auto_export_failure_after_ready(&db, MEETING, AT).is_none());
    let json = directory
        .path()
        .join("2026-12-05 00-00 — Synthetic meeting_01 — meeting_01.json");
    fs::remove_file(&json).expect("remove exported json");

    let (_audio_dir, importer) = test_audio();
    let (_, failures) = service::merge_speakers_and_export(
        &db,
        &importer,
        MEETING,
        &["SPK_00".to_string(), "SPK_01".to_string()],
        LATER,
    )
    .expect("merge speakers");
    assert!(failures.is_empty());
    assert!(json.is_file(), "merge must rewrite the auto-export files");
}

#[test]
fn unmatch_speaker_and_export_recreates_files() {
    let directory = tempfile::tempdir().expect("tempdir");
    let (_audio_dir, importer) = test_audio();
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));
    db.with_conn(|conn| {
        let person = PeopleRepo::create(
            conn,
            &NewPerson {
                display_name: Some("Person A".to_string()),
                aliases: Vec::new(),
                notes: None,
                color: None,
                created_at: AT.to_string(),
            },
        )?;
        let profile = VoiceProfilesRepo::create(
            conn,
            &NewVoiceProfile {
                person_id: person.id.clone(),
                embedding: vec![1.0, 0.0],
                model: "synthetic".to_string(),
                model_version: "1".to_string(),
                source_meeting_id: None,
                speech_ms: 60_000,
                samples: 2,
                quality: 0.9,
                status: ProfileStatus::Active,
                created_at: AT.to_string(),
                rejected_at: None,
            },
        )?;
        MeetingSpeakersRepo::create(
            conn,
            &cluster_with_turns(
                "SPK_00",
                vec![TimeRange {
                    start_ms: 0,
                    end_ms: 1_000,
                }],
                1_000,
                0.9,
            ),
        )?;
        let cluster = MeetingSpeakersRepo::get_by_label(conn, MEETING, "SPK_00")?.expect("cluster");
        MeetingSpeakersRepo::update_link_in(
            conn,
            &cluster.id,
            &SpeakerLinkUpdate {
                profile_id: Some(profile.id),
                person_id: Some(person.id),
                confidence: Some(0.9),
                runner_up: None,
                margin: None,
                candidates: Vec::new(),
                status: SpeakerStatus::Auto,
                link_source: Some(LinkSource::Auto),
                updated_at: AT.to_string(),
            },
            None,
        )?;
        SegmentsRepo::replace_for_meeting(
            conn,
            MEETING,
            &[NewSegment {
                start_ms: 0,
                end_ms: 1_000,
                local_label: "SPK_00".to_string(),
                text: "Synthetic line.".to_string(),
                words: Vec::new(),
                speakers: Vec::new(),
            }],
        )
    })
    .expect("fixture");
    save_auto_export(&db, directory.path(), true, "en");
    assert!(crate::export::auto_export_failure_after_ready(&db, MEETING, AT).is_none());
    let markdown = directory
        .path()
        .join("2026-12-05 00-00 — Synthetic meeting_01 — meeting_01.md");
    assert!(
        fs::read_to_string(&markdown)
            .expect("md")
            .contains("Person A")
    );
    fs::remove_file(&markdown).expect("remove exported markdown");

    let (_, failures) =
        service::unmatch_speaker_and_export(&db, &importer, MEETING, "SPK_00", LATER)
            .expect("unmatch speaker");
    assert!(failures.is_empty());
    let text = fs::read_to_string(&markdown).expect("md");
    assert!(!text.contains("Person A"));
}

#[test]
fn delete_person_and_export_rewrites_files_without_the_name() {
    let directory = tempfile::tempdir().expect("tempdir");
    let (_audio_dir, importer) = test_audio();
    let db = export_db(MeetingStatus::Ready);
    let person_id = db
        .with_conn(|conn| {
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let cluster =
                MeetingSpeakersRepo::get_by_label(conn, MEETING, "SPK_00")?.expect("cluster");
            confirm_cluster(conn, &cluster.id, &person.id, None);
            Ok(person.id)
        })
        .expect("person");
    save_auto_export(&db, directory.path(), true, "en");
    assert!(crate::export::auto_export_failure_after_ready(&db, MEETING, AT).is_none());
    let markdown = directory
        .path()
        .join("2026-12-05 00-00 — Synthetic meeting_01 — meeting_01.md");
    assert!(
        fs::read_to_string(&markdown)
            .expect("md")
            .contains("Person A")
    );
    fs::remove_file(&markdown).expect("remove exported markdown");

    let failures = service::delete_person_and_export(&db, &importer, &person_id, LATER)
        .expect("delete person");
    assert!(failures.is_empty());
    let text = fs::read_to_string(&markdown).expect("md");
    assert!(!text.contains("Person A"));
}

#[test]
fn deleting_a_meeting_keeps_auto_export_notes() {
    let directory = tempfile::tempdir().expect("tempdir");
    let app_root = tempfile::tempdir().expect("app root");
    let app_data = app_root.path().join("appdata");
    let importer = AudioImporter::new(&app_data);
    let db = export_db(MeetingStatus::Ready);
    save_auto_export(&db, directory.path(), true, "en");
    assert!(crate::export::auto_export_failure_after_ready(&db, MEETING, AT).is_none());
    let json = directory
        .path()
        .join("2026-12-05 00-00 — Synthetic meeting_01 — meeting_01.json");
    let markdown = directory
        .path()
        .join("2026-12-05 00-00 — Synthetic meeting_01 — meeting_01.md");
    let before = fs::read_to_string(&markdown).expect("md");

    let pipeline = runtime_state(&app_data);
    service::delete_meeting(&db, &importer, &pipeline, MEETING, false, LATER)
        .expect("delete meeting");

    assert!(json.is_file(), "deleting a meeting keeps exported notes");
    assert!(
        markdown.is_file(),
        "deleting a meeting keeps exported notes"
    );
    assert_eq!(fs::read_to_string(&markdown).expect("md"), before);
}

#[test]
fn local_mode_without_a_model_reports_model_missing_and_delete_clears_it() {
    let temp = tempfile::tempdir().expect("temp");
    let db = Database::open_in_memory().expect("open db");
    let secrets = MemorySecretStore::new();
    let paths = crate::AppPaths {
        app_data: temp.path().to_path_buf(),
        resource: None,
    };
    let env = EnvSettings::default();
    let models = model_catalog::resolve(None, &env, &paths.app_data, None);
    let runtime = Runtime::build(
        &AppSettings::fallback(),
        &models,
        &secrets,
        &env,
        &paths.app_data,
    );

    service::save_asr_settings(
        &db,
        &runtime,
        &secrets,
        &env,
        &paths,
        AsrSettingsInput {
            provider: "local-whisper".to_string(),
            base_url: None,
            model: None,
            language: None,
            api_key: None,
            clear_api_key: false,
            consent: false,
        },
        AT,
    )
    .expect("save local mode");
    assert_eq!(
        runtime.snapshot().asr_error,
        Some(crate::runtime::RuntimeIssue::AsrModelMissing)
    );

    let definition = crate::asr::catalog::find("whisper-tiny").expect("tiny");
    let model = crate::asr::catalog::model_path(&paths.app_data, &definition.id).expect("path");
    fs::create_dir_all(model.parent().expect("parent")).expect("dir");
    let file = fs::File::create(&model).expect("model");
    file.set_len(definition.size).expect("size");
    drop(file);
    crate::asr::catalog::write_marker(&paths.app_data, definition).expect("marker");
    let engine = temp.path().join("meetingmemory-whisper");
    fs::write(&engine, b"engine").expect("engine");
    let env = EnvSettings::from_pairs([(
        crate::asr::ENV_WHISPER,
        engine.to_str().expect("engine path"),
    )]);
    service::save_asr_settings(
        &db,
        &runtime,
        &secrets,
        &env,
        &paths,
        AsrSettingsInput {
            provider: "local-whisper".to_string(),
            base_url: None,
            model: Some("whisper-tiny".to_string()),
            language: None,
            api_key: None,
            clear_api_key: false,
            consent: false,
        },
        AT,
    )
    .expect("save model");
    assert!(runtime.snapshot().asr.is_some());
    service::delete_asr_model(&db, &runtime, &secrets, &env, &paths, "whisper-tiny")
        .expect("delete");
    assert!(!model.exists());
    assert_eq!(
        runtime.snapshot().asr_error,
        Some(crate::runtime::RuntimeIssue::AsrModelMissing)
    );
}

#[test]
fn saving_local_model_without_engine_persists_and_reports_engine_missing() {
    let temp = tempfile::tempdir().expect("temp");
    let db = Database::open_in_memory().expect("open db");
    let secrets = MemorySecretStore::new();
    let paths = crate::AppPaths {
        app_data: temp.path().to_path_buf(),
        resource: None,
    };
    let env = EnvSettings::default();
    let models = model_catalog::resolve(None, &env, &paths.app_data, None);
    let runtime = Runtime::build(
        &AppSettings::fallback(),
        &models,
        &secrets,
        &env,
        &paths.app_data,
    );

    let definition = crate::asr::catalog::find("whisper-tiny").expect("tiny");
    let model = crate::asr::catalog::model_path(&paths.app_data, &definition.id).expect("path");
    fs::create_dir_all(model.parent().expect("parent")).expect("dir");
    let file = fs::File::create(&model).expect("model");
    file.set_len(definition.size).expect("size");
    drop(file);
    crate::asr::catalog::write_marker(&paths.app_data, definition).expect("marker");

    service::save_asr_settings(
        &db,
        &runtime,
        &secrets,
        &env,
        &paths,
        AsrSettingsInput {
            provider: "local-whisper".to_string(),
            base_url: None,
            model: Some("whisper-tiny".to_string()),
            language: None,
            api_key: None,
            clear_api_key: false,
            consent: false,
        },
        AT,
    )
    .expect("save local model");
    assert_eq!(
        runtime.snapshot().asr_error,
        Some(crate::runtime::RuntimeIssue::AsrEngineMissing)
    );
    let stored = crate::settings::load_asr(&db, &secrets, &env).expect("load");
    assert_eq!(stored.local_model_id(), Some("whisper-tiny"));

    service::save_asr_settings(
        &db,
        &runtime,
        &secrets,
        &env,
        &paths,
        AsrSettingsInput {
            provider: "local-whisper".to_string(),
            base_url: None,
            model: Some("whisper-base".to_string()),
            language: None,
            api_key: None,
            clear_api_key: false,
            consent: false,
        },
        AT,
    )
    .expect("save missing model");
    assert_eq!(
        runtime.snapshot().asr_error,
        Some(crate::runtime::RuntimeIssue::AsrModelMissing)
    );
    let stored = crate::settings::load_asr(&db, &secrets, &env).expect("load");
    assert_eq!(stored.local_model_id(), Some("whisper-base"));
}

#[test]
#[ignore = "requires a staged whisper engine and a local small model"]
fn manual_small_model_flow_with_staged_engine() {
    let engine = std::env::var("MEETINGMEMORY_WHISPER").expect("engine");
    let source_model = std::env::var("MEETINGMEMORY_WHISPER_SMOKE_MODEL").expect("model path");
    let audio = std::env::var("MEETINGMEMORY_WHISPER_SMOKE_AUDIO").expect("audio path");
    let temp = tempfile::tempdir().expect("temp");
    let db = Database::open_in_memory().expect("open db");
    let secrets = MemorySecretStore::new();
    let paths = crate::AppPaths {
        app_data: temp.path().to_path_buf(),
        resource: None,
    };
    let env = EnvSettings::from_pairs([(crate::asr::ENV_WHISPER, engine)]);
    let models = model_catalog::resolve(None, &env, &paths.app_data, None);
    let runtime = Runtime::build(
        &AppSettings::fallback(),
        &models,
        &secrets,
        &env,
        &paths.app_data,
    );
    assert_eq!(
        runtime.snapshot().asr_error,
        Some(crate::runtime::RuntimeIssue::AsrModelMissing)
    );

    service::save_asr_settings(
        &db,
        &runtime,
        &secrets,
        &env,
        &paths,
        AsrSettingsInput {
            provider: "local-whisper".to_string(),
            base_url: None,
            model: Some("whisper-small".to_string()),
            language: Some("en".to_string()),
            api_key: None,
            clear_api_key: false,
            consent: false,
        },
        AT,
    )
    .expect("save selection without a model");
    assert_eq!(
        runtime.snapshot().asr_error,
        Some(crate::runtime::RuntimeIssue::AsrModelMissing)
    );

    let definition = crate::asr::catalog::find("whisper-small").expect("small");
    let destination =
        crate::asr::catalog::model_path(&paths.app_data, &definition.id).expect("model path");
    fs::create_dir_all(destination.parent().expect("parent")).expect("dir");
    fs::copy(source_model, &destination).expect("copy model");
    crate::asr::catalog::write_marker(&paths.app_data, definition).expect("marker");

    service::save_asr_settings(
        &db,
        &runtime,
        &secrets,
        &env,
        &paths,
        AsrSettingsInput {
            provider: "local-whisper".to_string(),
            base_url: None,
            model: Some("whisper-small".to_string()),
            language: Some("en".to_string()),
            api_key: None,
            clear_api_key: false,
            consent: false,
        },
        AT,
    )
    .expect("save selection with a model");
    assert_eq!(runtime.snapshot().asr_error, None);
    let transcript = runtime
        .asr()
        .expect("local client")
        .transcribe(Path::new(&audio), Some("en"))
        .expect("transcribe");
    assert!(transcript.word_timestamps);
    assert!(!transcript.words.is_empty());
}

#[test]
#[ignore = "downloads whisper-small and requires a staged whisper engine"]
fn manual_small_download_activation_and_transcription() {
    let engine = std::env::var("MEETINGMEMORY_WHISPER").expect("engine");
    let audio = std::env::var("MEETINGMEMORY_WHISPER_SMOKE_AUDIO").expect("audio path");
    let temp = tempfile::tempdir().expect("temp");
    let app_data = temp.path().to_path_buf();
    let definition = crate::asr::catalog::find("whisper-small").expect("small");
    let registry = std::sync::Arc::new(crate::settings::DownloadRegistry::default());
    let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
    runtime
        .block_on(crate::settings::models_download::download_asr(
            registry,
            &app_data,
            definition,
            |_| {},
        ))
        .expect("download small");
    let model = crate::asr::catalog::model_path(&app_data, &definition.id).expect("path");
    assert!(model.is_file());
    assert!(
        crate::asr::catalog::marker_path(&app_data, &definition.id)
            .expect("marker")
            .is_file()
    );

    let db = Database::open_in_memory().expect("open db");
    let secrets = MemorySecretStore::new();
    let paths = crate::AppPaths {
        app_data,
        resource: None,
    };
    let env = EnvSettings::from_pairs([(crate::asr::ENV_WHISPER, engine)]);
    let models = model_catalog::resolve(None, &env, &paths.app_data, None);
    let runtime = Runtime::build(
        &AppSettings::fallback(),
        &models,
        &secrets,
        &env,
        &paths.app_data,
    );
    assert!(runtime.snapshot().asr.is_some());
    assert_eq!(runtime.snapshot().asr_error, None);
    let transcript = runtime
        .asr()
        .expect("local client")
        .transcribe(Path::new(&audio), Some("en"))
        .expect("transcribe");
    assert!(transcript.word_timestamps);
    assert!(!transcript.words.is_empty());
    let _ = db;
}

// ---------------------------------------------------------------------------
// Reprocess and delete meeting (UX-009)
// ---------------------------------------------------------------------------

fn runtime_state(app_data: &Path) -> Runtime {
    let secrets = MemorySecretStore::new();
    let env = EnvSettings::default();
    let models = model_catalog::resolve(None, &env, app_data, None);
    Runtime::build(&AppSettings::fallback(), &models, &secrets, &env, app_data)
}

fn write_audio(importer: &AudioImporter, meeting_id: &str) {
    fs::create_dir_all(importer.audio_dir()).expect("audio dir");
    fs::write(
        importer.audio_dir().join(format!("{meeting_id}.wav")),
        b"synthetic",
    )
    .expect("write audio");
}

fn meeting_cluster(meeting_id: &str, label: &str) -> NewMeetingSpeaker {
    NewMeetingSpeaker {
        meeting_id: meeting_id.to_string(),
        local_label: label.to_string(),
        turns: vec![TimeRange {
            start_ms: 0,
            end_ms: 1_000,
        }],
        speech_ms: 60_000,
        samples: 4,
        embedding: vec![1.0, 0.0],
        model: "synthetic".to_string(),
        model_version: "1".to_string(),
        quality: 0.9,
        created_at: AT.to_string(),
        exclusive_turns: Vec::new(),
        active_turns: Vec::new(),
    }
}

fn create_person_with_profile(
    conn: &mut rusqlite::Connection,
    name: &str,
    source_meeting: &str,
) -> (String, String) {
    let person = PeopleRepo::create(
        conn,
        &NewPerson {
            display_name: Some(name.to_string()),
            aliases: Vec::new(),
            notes: None,
            color: None,
            created_at: AT.to_string(),
        },
    )
    .expect("person");
    let profile = VoiceProfilesRepo::create(
        conn,
        &NewVoiceProfile {
            person_id: person.id.clone(),
            embedding: vec![1.0, 0.0],
            model: "synthetic".to_string(),
            model_version: "1".to_string(),
            source_meeting_id: Some(source_meeting.to_string()),
            speech_ms: 60_000,
            samples: 4,
            quality: 0.9,
            status: ProfileStatus::Active,
            created_at: AT.to_string(),
            rejected_at: None,
        },
    )
    .expect("profile");
    (person.id, profile.id)
}

#[test]
fn reprocess_resets_transcript_state_and_keeps_identity_data() {
    let directory = tempfile::tempdir().expect("tempdir");
    let app_data = directory.path().join("appdata");
    let importer = AudioImporter::new(&app_data);
    let db = Database::open_in_memory().expect("open db");
    create_meeting(
        &db,
        new_meeting(MEETING, AT, MeetingStatus::Ready, Some("ignored.wav")),
    );
    write_audio(&importer, MEETING);
    create_job(&db, MEETING, JobStatus::Done, 1, None);

    let person_id = db
        .with_conn(|conn| {
            let (person_id, profile_id) = create_person_with_profile(conn, "Person A", MEETING);
            let cluster = MeetingSpeakersRepo::create(conn, &meeting_cluster(MEETING, "SPK_00"))?;
            confirm_cluster(conn, &cluster.id, &person_id, Some(&profile_id));
            SegmentsRepo::replace_for_meeting(
                conn,
                MEETING,
                &[segment("SPK_00", "Synthetic text")],
            )?;
            Ok(person_id)
        })
        .expect("fixture");

    let pipeline = runtime_state(&app_data);
    let result = service::reprocess_meeting(
        &db,
        &importer,
        &pipeline,
        MEETING,
        LATER,
        runtime(true, true),
    )
    .expect("reprocess");

    assert!(result.job_id > 0);
    assert_eq!(result.detail.meeting.status, MeetingStatus::Imported);
    assert!(result.detail.speakers.is_empty());
    assert!(result.detail.segments.is_empty());
    assert_eq!(result.detail.job.expect("job").status, JobStatus::Pending);

    let jobs = db
        .with_conn(|conn| JobsRepo::list_by_meeting(conn, MEETING))
        .expect("jobs");
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].status, JobStatus::Pending);

    assert!(
        db.with_conn(|conn| PeopleRepo::get(conn, &person_id))
            .expect("person")
            .is_some()
    );
    assert_eq!(
        db.with_conn(|conn| VoiceProfilesRepo::list_by_person(conn, &person_id))
            .expect("profiles")
            .len(),
        1
    );

    let error = service::reprocess_meeting(
        &db,
        &importer,
        &pipeline,
        MEETING,
        LATER,
        runtime(true, true),
    )
    .expect_err("active job");
    assert_eq!(error.code, UiErrorCode::JobInProgress);

    fs::remove_file(importer.audio_dir().join(format!("{MEETING}.wav"))).expect("remove audio");
    let error = service::reprocess_meeting(
        &db,
        &importer,
        &pipeline,
        MEETING,
        LATER,
        runtime(true, true),
    )
    .expect_err("missing audio");
    assert_eq!(error.code, UiErrorCode::MeetingAudioMissing);

    let error = service::reprocess_meeting(
        &db,
        &importer,
        &pipeline,
        "bad id",
        LATER,
        runtime(true, true),
    )
    .expect_err("invalid id");
    assert_eq!(error.code, UiErrorCode::InvalidMeetingId);
}

#[test]
fn delete_meeting_offers_profiles_only_for_people_seen_only_here() {
    const MEETING_B: &str = "meeting_02";
    let directory = tempfile::tempdir().expect("tempdir");
    let app_data = directory.path().join("appdata");
    let importer = AudioImporter::new(&app_data);
    let db = Database::open_in_memory().expect("open db");
    create_meeting(
        &db,
        new_meeting(MEETING, AT, MeetingStatus::Ready, Some("ignored.wav")),
    );
    create_meeting(
        &db,
        new_meeting(MEETING_B, AT, MeetingStatus::Ready, Some("ignored.wav")),
    );
    write_audio(&importer, MEETING);
    write_audio(&importer, MEETING_B);
    create_job(&db, MEETING, JobStatus::Done, 1, None);

    let (person_a, profile_a, person_b, profile_b) = db
        .with_conn(|conn| {
            let (person_a, profile_a) = create_person_with_profile(conn, "Person A", MEETING);
            let (person_b, profile_b) = create_person_with_profile(conn, "Person B", MEETING);
            let cluster_a = MeetingSpeakersRepo::create(conn, &meeting_cluster(MEETING, "SPK_00"))?;
            confirm_cluster(conn, &cluster_a.id, &person_a, Some(&profile_a));
            let cluster_b = MeetingSpeakersRepo::create(conn, &meeting_cluster(MEETING, "SPK_01"))?;
            confirm_cluster(conn, &cluster_b.id, &person_b, Some(&profile_b));
            let cluster_b2 =
                MeetingSpeakersRepo::create(conn, &meeting_cluster(MEETING_B, "SPK_00"))?;
            confirm_cluster(conn, &cluster_b2.id, &person_b, Some(&profile_b));
            SegmentsRepo::replace_for_meeting(conn, MEETING, &[segment("SPK_00", "Synthetic")])?;
            Ok((person_a, profile_a, person_b, profile_b))
        })
        .expect("fixture");

    let info = service::meeting_deletion_info(&db, MEETING).expect("info");
    assert_eq!(info.profiles_deletable, 1);
    assert_eq!(info.profiles_kept_shared, 1);
    assert_eq!(info.people_deletable.len(), 1);
    assert_eq!(info.people_deletable[0].person_id, person_a);
    assert_eq!(info.people_shared.len(), 1);
    assert_eq!(info.people_shared[0].person_id, person_b);

    let pipeline = runtime_state(&app_data);
    let result =
        service::delete_meeting(&db, &importer, &pipeline, MEETING, true, AT).expect("delete");
    assert_eq!(result.profiles_deleted, 1);
    assert_eq!(result.people_deleted, 1);
    assert_eq!(result.profiles_kept_shared, 1);
    assert_eq!(result.profiles_kept_by_choice, 0);
    assert!(result.audio_removed);

    assert!(
        db.with_conn(|conn| MeetingsRepo::get(conn, MEETING))
            .expect("meeting")
            .is_none()
    );
    assert!(
        db.with_conn(|conn| MeetingsRepo::get(conn, MEETING_B))
            .expect("meeting b")
            .is_some()
    );
    assert!(
        db.with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, MEETING))
            .expect("clusters")
            .is_empty()
    );
    assert!(
        db.with_conn(|conn| SegmentsRepo::list_by_meeting(conn, MEETING))
            .expect("segments")
            .is_empty()
    );
    assert!(
        db.with_conn(|conn| JobsRepo::list_by_meeting(conn, MEETING))
            .expect("jobs")
            .is_empty()
    );
    assert!(!importer.audio_dir().join(format!("{MEETING}.wav")).exists());
    assert!(
        importer
            .audio_dir()
            .join(format!("{MEETING_B}.wav"))
            .exists()
    );

    let person_a = db
        .with_conn(|conn| PeopleRepo::get(conn, &person_a))
        .expect("person a")
        .expect("row");
    assert!(person_a.deleted_at.is_some());
    let person_b = db
        .with_conn(|conn| PeopleRepo::get(conn, &person_b))
        .expect("person b")
        .expect("row");
    assert!(person_b.deleted_at.is_none());
    assert!(
        db.with_conn(|conn| VoiceProfilesRepo::get(conn, &profile_a))
            .expect("profile a")
            .is_none()
    );
    assert!(
        db.with_conn(|conn| VoiceProfilesRepo::get(conn, &profile_b))
            .expect("profile b")
            .is_some()
    );

    let error = service::meeting_deletion_info(&db, MEETING).expect_err("deleted");
    assert_eq!(error.code, UiErrorCode::MeetingNotFound);
}

#[test]
fn delete_meeting_removes_a_speaker_without_a_voice_profile() {
    let directory = tempfile::tempdir().expect("tempdir");
    let app_data = directory.path().join("appdata");
    let importer = AudioImporter::new(&app_data);
    let db = Database::open_in_memory().expect("open db");
    create_meeting(
        &db,
        new_meeting(MEETING, AT, MeetingStatus::Ready, Some("ignored.wav")),
    );
    write_audio(&importer, MEETING);

    let person_id = db
        .with_conn(|conn| {
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let cluster = MeetingSpeakersRepo::create(conn, &meeting_cluster(MEETING, "SPK_00"))?;
            confirm_cluster(conn, &cluster.id, &person.id, None);
            Ok(person.id)
        })
        .expect("fixture");

    let info = service::meeting_deletion_info(&db, MEETING).expect("info");
    assert_eq!(info.profiles_deletable, 0);
    assert_eq!(info.people_deletable.len(), 1);
    assert_eq!(info.people_deletable[0].person_id, person_id);

    let pipeline = runtime_state(&app_data);
    let result =
        service::delete_meeting(&db, &importer, &pipeline, MEETING, true, AT).expect("delete");
    assert_eq!(result.profiles_deleted, 0);
    assert_eq!(result.people_deleted, 1);

    let person = db
        .with_conn(|conn| PeopleRepo::get(conn, &person_id))
        .expect("person")
        .expect("row");
    assert!(person.deleted_at.is_some());
}

#[test]
fn delete_meeting_keeps_profiles_when_the_user_declines() {
    let directory = tempfile::tempdir().expect("tempdir");
    let app_data = directory.path().join("appdata");
    let importer = AudioImporter::new(&app_data);
    let db = Database::open_in_memory().expect("open db");
    create_meeting(
        &db,
        new_meeting(MEETING, AT, MeetingStatus::Ready, Some("ignored.wav")),
    );
    write_audio(&importer, MEETING);

    let (person_id, profile_id) = db
        .with_conn(|conn| {
            let (person_id, profile_id) = create_person_with_profile(conn, "Person A", MEETING);
            let cluster = MeetingSpeakersRepo::create(conn, &meeting_cluster(MEETING, "SPK_00"))?;
            confirm_cluster(conn, &cluster.id, &person_id, Some(&profile_id));
            Ok((person_id, profile_id))
        })
        .expect("fixture");

    let pipeline = runtime_state(&app_data);
    let result =
        service::delete_meeting(&db, &importer, &pipeline, MEETING, false, AT).expect("delete");
    assert_eq!(result.profiles_deleted, 0);
    assert_eq!(result.people_deleted, 0);
    assert_eq!(result.profiles_kept_shared, 0);
    assert_eq!(result.profiles_kept_by_choice, 1);
    assert!(result.audio_removed);
    assert!(
        db.with_conn(|conn| VoiceProfilesRepo::get(conn, &profile_id))
            .expect("profile")
            .is_some()
    );
    let person = db
        .with_conn(|conn| PeopleRepo::get(conn, &person_id))
        .expect("person")
        .expect("row");
    assert!(person.deleted_at.is_none());
}

#[test]
fn delete_meeting_rejects_active_jobs_and_ignores_missing_audio() {
    const MEETING_B: &str = "meeting_02";
    let directory = tempfile::tempdir().expect("tempdir");
    let app_data = directory.path().join("appdata");
    let importer = AudioImporter::new(&app_data);
    let db = Database::open_in_memory().expect("open db");
    create_meeting(
        &db,
        new_meeting(MEETING, AT, MeetingStatus::Processing, Some("ignored.wav")),
    );
    create_job(&db, MEETING, JobStatus::Pending, 0, None);
    create_meeting(
        &db,
        new_meeting(MEETING_B, AT, MeetingStatus::Ready, Some("ignored.wav")),
    );

    let pipeline = runtime_state(&app_data);
    let error = service::delete_meeting(&db, &importer, &pipeline, MEETING, false, AT)
        .expect_err("active job");
    assert_eq!(error.code, UiErrorCode::JobInProgress);
    assert!(
        db.with_conn(|conn| MeetingsRepo::get(conn, MEETING))
            .expect("meeting")
            .is_some()
    );

    let result =
        service::delete_meeting(&db, &importer, &pipeline, MEETING_B, false, AT).expect("delete");
    assert!(!result.audio_removed);

    let error = service::delete_meeting(&db, &importer, &pipeline, "bad id", false, AT)
        .expect_err("invalid id");
    assert_eq!(error.code, UiErrorCode::InvalidMeetingId);
    let error = service::delete_meeting(&db, &importer, &pipeline, "meeting_missing", false, AT)
        .expect_err("missing");
    assert_eq!(error.code, UiErrorCode::MeetingNotFound);
}

#[test]
fn reprocess_and_delete_report_busy_while_another_pipeline_runs() {
    let directory = tempfile::tempdir().expect("tempdir");
    let app_data = directory.path().join("appdata");
    let importer = AudioImporter::new(&app_data);
    let db = Database::open_in_memory().expect("open db");
    create_meeting(
        &db,
        new_meeting(MEETING, AT, MeetingStatus::Ready, Some("ignored.wav")),
    );
    write_audio(&importer, MEETING);
    let pipeline = runtime_state(&app_data);

    let error = pipeline
        .with_pipeline(|| service::delete_meeting(&db, &importer, &pipeline, MEETING, false, AT))
        .expect_err("busy delete");
    assert_eq!(error.code, UiErrorCode::JobInProgress);
    assert!(
        db.with_conn(|conn| MeetingsRepo::get(conn, MEETING))
            .expect("meeting")
            .is_some()
    );

    let error = pipeline
        .with_pipeline(|| {
            service::reprocess_meeting(
                &db,
                &importer,
                &pipeline,
                MEETING,
                LATER,
                runtime(true, true),
            )
        })
        .expect_err("busy reprocess");
    assert_eq!(error.code, UiErrorCode::JobInProgress);
    assert!(
        db.with_conn(|conn| JobsRepo::list_by_meeting(conn, MEETING))
            .expect("jobs")
            .is_empty()
    );
}

// ---------------------------------------------------------------------------
// UX-002: per-meeting name visibility, clips and audio flags
// ---------------------------------------------------------------------------

#[test]
fn hidden_name_hides_segment_speaker_and_marks_the_cluster() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));
    let person_id = db
        .with_conn(|conn| {
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let cluster = MeetingSpeakersRepo::create(
                conn,
                &cluster_with_turns(
                    "SPK_00",
                    vec![TimeRange {
                        start_ms: 0,
                        end_ms: 5_000,
                    }],
                    5_000,
                    0.9,
                ),
            )?;
            confirm_cluster(conn, &cluster.id, &person.id, None);
            SegmentsRepo::replace_for_meeting(
                conn,
                MEETING,
                &[NewSegment {
                    start_ms: 0,
                    end_ms: 5_000,
                    local_label: "SPK_00".to_string(),
                    text: "Synthetic text".to_string(),
                    words: Vec::new(),
                    speakers: Vec::new(),
                }],
            )?;
            Ok(person.id)
        })
        .expect("fixture");

    let detail = service::meeting_detail(&db, MEETING).expect("detail");
    assert!(!detail.speakers[0].name_hidden);
    assert_eq!(detail.speakers[0].name.as_deref(), Some("Person A"));
    assert_eq!(detail.segments[0].speaker_name.as_deref(), Some("Person A"));

    db.with_conn(|conn| {
        crate::db::name_visibility::NameVisibilityRepo::hide_in_all_meetings(conn, &person_id, AT)
    })
    .expect("hide");

    let detail = service::meeting_detail(&db, MEETING).expect("hidden detail");
    assert!(detail.speakers[0].name_hidden);
    // The editable name stays available for the review form.
    assert_eq!(detail.speakers[0].name.as_deref(), Some("Person A"));
    assert_eq!(
        detail.speakers[0].person_id.as_deref(),
        Some(person_id.as_str())
    );
    assert!(detail.segments[0].speaker_name.is_none());
    assert_eq!(
        detail.segments[0].speaker_id.as_deref(),
        Some(person_id.as_str())
    );
}

#[test]
fn person_card_lists_playable_clips_and_audio_availability() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(
        &db,
        new_meeting(MEETING, AT, MeetingStatus::Ready, Some("synthetic.wav")),
    );
    let person_id = db
        .with_conn(|conn| {
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let first = MeetingSpeakersRepo::create(
                conn,
                &cluster_with_turns(
                    "SPK_00",
                    vec![TimeRange {
                        start_ms: 0,
                        end_ms: 20_000,
                    }],
                    20_000,
                    0.9,
                ),
            )?;
            confirm_cluster(conn, &first.id, &person.id, None);
            let second = MeetingSpeakersRepo::create(
                conn,
                &cluster_with_turns(
                    "SPK_01",
                    vec![
                        TimeRange {
                            start_ms: 30_000,
                            end_ms: 40_000,
                        },
                        TimeRange {
                            start_ms: 45_000,
                            end_ms: 70_000,
                        },
                    ],
                    35_000,
                    0.9,
                ),
            )?;
            confirm_cluster(conn, &second.id, &person.id, None);
            SegmentsRepo::replace_for_meeting(
                conn,
                MEETING,
                &[
                    NewSegment {
                        start_ms: 1_000,
                        end_ms: 2_000,
                        local_label: "SPK_00".to_string(),
                        text: "Short".to_string(),
                        words: Vec::new(),
                        speakers: Vec::new(),
                    },
                    NewSegment {
                        start_ms: 3_000,
                        end_ms: 15_000,
                        local_label: "SPK_00".to_string(),
                        text: "A longer synthetic sentence".to_string(),
                        words: Vec::new(),
                        speakers: Vec::new(),
                    },
                    NewSegment {
                        start_ms: 16_000,
                        end_ms: 17_000,
                        local_label: "SPK_00".to_string(),
                        text: "Another".to_string(),
                        words: Vec::new(),
                        speakers: Vec::new(),
                    },
                    NewSegment {
                        start_ms: 18_000,
                        end_ms: 19_000,
                        local_label: "SPK_00".to_string(),
                        text: "   ".to_string(),
                        words: Vec::new(),
                        speakers: Vec::new(),
                    },
                    // Overlaps SPK_01 and must never be offered as a clip.
                    NewSegment {
                        start_ms: 35_000,
                        end_ms: 36_000,
                        local_label: "SPK_00".to_string(),
                        text: "overlapping synthetic speech".to_string(),
                        words: Vec::new(),
                        speakers: Vec::new(),
                    },
                ],
            )?;
            Ok(person.id)
        })
        .expect("fixture");

    let detail = service::get_person(&db, &person_id).expect("detail");
    assert_eq!(detail.hidden_meetings, 0);
    assert_eq!(detail.meetings.len(), 1);
    let meeting = &detail.meetings[0];
    assert!(meeting.audio_available);
    assert!(!meeting.name_hidden);
    assert_eq!(meeting.clusters.len(), 2);

    let first = &meeting.clusters[0];
    assert_eq!(first.local_label, "SPK_00");
    assert_eq!(first.clips.len(), 3);
    // Sorted by start, empty text dropped, long window capped at 8 s.
    assert_eq!(first.clips[0].start_ms, 1_000);
    assert_eq!(first.clips[0].text.as_deref(), Some("Short"));
    assert_eq!(first.clips[1].start_ms, 3_000);
    assert_eq!(first.clips[1].end_ms, 11_000);
    assert_eq!(first.clips[2].start_ms, 16_000);
    assert!(
        first.clips.iter().all(|clip| clip.start_ms != 35_000),
        "a clip overlapping another cluster must be filtered"
    );

    let second = &meeting.clusters[1];
    assert_eq!(second.local_label, "SPK_01");
    assert_eq!(second.clips.len(), 1);
    assert_eq!(second.clips[0].start_ms, 45_000);
    assert_eq!(second.clips[0].end_ms, 53_000);
    assert!(second.clips[0].text.is_none());

    db.with_conn(|conn| {
        crate::db::name_visibility::NameVisibilityRepo::hide_in_all_meetings(conn, &person_id, AT)
    })
    .expect("hide");
    let detail = service::get_person(&db, &person_id).expect("hidden detail");
    assert_eq!(detail.hidden_meetings, 1);
    assert!(detail.meetings[0].name_hidden);
}

#[test]
fn update_person_service_applies_name_scope() {
    let db = Database::open_in_memory().expect("open db");
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Ready, None));
    let person_id = db
        .with_conn(|conn| {
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let cluster = MeetingSpeakersRepo::create(
                conn,
                &cluster_with_turns(
                    "SPK_00",
                    vec![TimeRange {
                        start_ms: 0,
                        end_ms: 1_000,
                    }],
                    1_000,
                    0.9,
                ),
            )?;
            confirm_cluster(conn, &cluster.id, &person.id, None);
            Ok(person.id)
        })
        .expect("fixture");

    let updated = service::update_person(
        &db,
        &person_id,
        super::dto::PersonUpdateInput {
            name: Some("Person B".to_string()),
            aliases: Vec::new(),
            notes: None,
            color: None,
            name_scope: Some(super::dto::NameScopeInput::Future),
        },
        LATER,
    )
    .expect("future scope");
    assert_eq!(updated.person.name.as_deref(), Some("Person B"));
    assert_eq!(updated.hidden_meetings, 1);
    assert!(updated.meetings[0].name_hidden);

    let updated = service::update_person(
        &db,
        &person_id,
        super::dto::PersonUpdateInput {
            name: Some("Person B".to_string()),
            aliases: Vec::new(),
            notes: None,
            color: None,
            name_scope: Some(super::dto::NameScopeInput::All),
        },
        LATER,
    )
    .expect("all scope");
    assert_eq!(updated.hidden_meetings, 0);
    assert!(!updated.meetings[0].name_hidden);
}

// ---------------------------------------------------------------------------
// Voice examples (UX-019 / UX-021)
// ---------------------------------------------------------------------------

fn write_normalized_wav(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("audio dir");
    }
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).expect("wav");
    for index in 0..(20_000 * 16_000 / 1_000) {
        let value = ((index as f32 * 0.01).sin() * 800.0) as i16;
        writer.write_sample(value).expect("sample");
    }
    writer.finalize().expect("finalize");
}

#[test]
fn voice_examples_are_listed_without_paths_and_have_a_safe_source() {
    let directory = tempfile::tempdir().expect("tempdir");
    let importer = AudioImporter::new(directory.path().join("appdata"));
    let db = Database::open_in_memory().expect("open db");
    let audio = importer.audio_dir().join(format!("{MEETING}.wav"));
    write_normalized_wav(&audio);
    create_meeting(
        &db,
        new_meeting(MEETING, AT, MeetingStatus::Ready, audio.to_str()),
    );

    let person_id = db
        .with_conn(|conn| {
            let person = PeopleRepo::create(
                conn,
                &NewPerson {
                    display_name: Some("Person A".to_string()),
                    aliases: Vec::new(),
                    notes: None,
                    color: None,
                    created_at: AT.to_string(),
                },
            )?;
            let cluster = MeetingSpeakersRepo::create(
                conn,
                &cluster_with_turns(
                    "SPK_00",
                    vec![TimeRange {
                        start_ms: 0,
                        end_ms: 10_000,
                    }],
                    10_000,
                    0.80,
                ),
            )?;
            confirm_cluster(conn, &cluster.id, &person.id, None);
            Ok(person.id)
        })
        .expect("fixture");

    let view = service::ensure_voice_examples(&db, &importer, &person_id, LATER)
        .expect("ensure voice examples");
    assert_eq!(view.person_id, person_id);
    assert_eq!(view.name.as_deref(), Some("Person A"));
    assert_eq!(view.examples.len(), 1);
    let first = &view.examples[0];
    assert_eq!(
        first.category,
        crate::voices::VoiceExampleCategory::Excellent
    );
    assert!(first.audio_available);
    assert!(first.duration_ms >= 3_000);
    assert_eq!(
        first.source_meeting_title.as_deref(),
        Some("Synthetic meeting_01")
    );

    let serialized = serde_json::to_string(&view).expect("serialize");
    assert!(!serialized.contains("embedding"));
    assert!(!serialized.contains("audioPath"));
    assert!(!serialized.contains("audio_path"));
    assert!(!serialized.contains("voices/"));

    let source = service::voice_example_source(&importer, &person_id, &first.id)
        .expect("source")
        .expect("present");
    assert!(source.ends_with(".wav"));
    assert!(Path::new(&source).is_file());

    let listed = service::list_voice_examples(&db, &importer, &person_id).expect("list");
    assert_eq!(listed.examples, view.examples);
}

#[test]
fn import_leaves_no_deadline_outside_days_mode() {
    if !tools_available() {
        eprintln!("skipping ffmpeg integration test: tools are not available");
        return;
    }
    for mode in [None, Some("keep"), Some("after_processing")] {
        let directory = tempfile::tempdir().expect("tempdir");
        let source = directory.path().join("Synthetic sync.wav");
        write_synthetic_wav(&source);
        let importer = AudioImporter::new(directory.path().join("appdata"));
        let db = Database::open_in_memory().expect("open db");
        if let Some(mode) = mode {
            db.with_conn(|conn| SettingsRepo::set_retention_mode(conn, mode))
                .expect("retention mode");
        }

        let item = service::import_meeting(&db, &importer, &source, AT).expect("import");
        let meeting = db
            .with_conn(|conn| MeetingsRepo::get(conn, &item.id))
            .expect("lookup")
            .expect("meeting");
        assert!(
            meeting.audio_delete_after.is_none(),
            "mode {mode:?} must not schedule deletion"
        );
    }
}

// ---------------------------------------------------------------------------
// Incoming recordings folder (UX-015)
// ---------------------------------------------------------------------------

fn future_now(offset_ms: i64) -> String {
    let base = queue::parse_rfc3339_ms(&queue::now_rfc3339()).expect("now");
    queue::format_rfc3339_ms(base + offset_ms)
}

fn write_distinct_wav(path: &Path, marker: u8) {
    write_synthetic_wav(path);
    let mut bytes = fs::read(path).expect("read wav");
    let last = bytes.len() - 1;
    bytes[last] ^= marker;
    fs::write(path, bytes).expect("write wav");
}

#[test]
fn import_folder_settings_are_saved_validated_and_exposed() {
    let directory = tempfile::tempdir().expect("tempdir");
    let watched = directory.path().join("watched");
    std::fs::create_dir(&watched).expect("watched dir");
    let db = Database::open_in_memory().expect("open db");

    service::save_import_folder(&db, Some(format!(" {} ", watched.display())))
        .expect("save folder");

    let stored = db
        .with_conn(|conn| SettingsRepo::import_dir(conn))
        .expect("read");
    let canonical = watched.canonicalize().expect("canonical");
    assert_eq!(stored.as_deref(), Some(canonical.to_str().expect("utf8")));

    let env = EnvSettings::default();
    let secrets = MemorySecretStore::new();
    let paths = crate::AppPaths {
        app_data: std::path::PathBuf::from("unused-test-dir"),
        resource: None,
    };
    let settings = AppSettings::fallback();
    let models = model_catalog::resolve(None, &env, &paths.app_data, None);
    let runtime = Runtime::build(&settings, &models, &secrets, &env, &paths.app_data);
    let view = service::settings_view(&db, &runtime, &secrets, &paths, &env).expect("view");
    assert_eq!(
        view.import_folder.dir.as_deref(),
        Some(canonical.to_str().expect("utf8"))
    );
    assert!(view.import_folder.dir_available);
    assert!(view.import_folder.dir_error.is_none());
    assert_eq!(view.import_folder.new_count, 0);
    assert_eq!(
        view.import_folder.extensions,
        watch::SUPPORTED_EXTENSIONS
            .iter()
            .map(|extension| extension.to_string())
            .collect::<Vec<_>>()
    );

    std::fs::write(watched.join("pending.mp3"), b"synthetic pending").expect("write");
    let gate = watch::ScanGate::new();
    let now = future_now(20_000);
    let scanned = service::scan_import_folder(&db, &now, &gate).expect("scan");
    assert_eq!(scanned.new_count, 1);
    assert_eq!(
        db.with_conn(|conn| WatchedFilesRepo::count_new(conn))
            .expect("count"),
        1
    );

    service::save_import_folder(&db, None).expect("clear folder");
    let view = service::settings_view(&db, &runtime, &secrets, &paths, &env).expect("view");
    assert!(view.import_folder.dir.is_none());
    assert!(!view.import_folder.dir_available);
    assert!(view.import_folder.dir_error.is_none());
    assert_eq!(view.import_folder.new_count, 0);
    assert_eq!(
        db.with_conn(|conn| WatchedFilesRepo::count_new(conn))
            .expect("count"),
        0
    );

    let missing = watched.join("missing");
    let error = service::save_import_folder(&db, Some(missing.to_string_lossy().into_owned()))
        .expect_err("missing dir");
    assert_eq!(error.code, UiErrorCode::ImportDirMissing);
    let serialized = serde_json::to_string(&error).expect("error");
    assert!(!serialized.contains(&missing.to_string_lossy().to_string()));

    let file = directory.path().join("plain.txt");
    std::fs::write(&file, b"synthetic").expect("write");
    let error = service::save_import_folder(&db, Some(file.to_string_lossy().into_owned()))
        .expect_err("file instead of dir");
    assert_eq!(error.code, UiErrorCode::ImportDirMissing);
}

#[test]
fn import_folder_setting_survives_restart() {
    let directory = tempfile::tempdir().expect("tempdir");
    let watched = directory.path().join("watched");
    std::fs::create_dir(&watched).expect("watched dir");
    let db_path = directory.path().join("meetingmemory.sqlite3");
    let canonical = watched.canonicalize().expect("canonical");

    {
        let db = Database::open(&db_path).expect("open");
        service::save_import_folder(&db, Some(watched.to_string_lossy().into_owned()))
            .expect("save");
    }
    {
        let db = Database::open(&db_path).expect("reopen");
        let stored = db
            .with_conn(|conn| SettingsRepo::import_dir(conn))
            .expect("read");
        assert_eq!(stored.as_deref(), Some(canonical.to_str().expect("utf8")));
    }
}

#[test]
fn scan_import_folder_upserts_and_filters_candidates() {
    let directory = tempfile::tempdir().expect("tempdir");
    let watched = directory.path().join("watched");
    std::fs::create_dir(&watched).expect("watched dir");
    let call = watched.join("call.mp3");
    let other = watched.join("talk.WAV");
    std::fs::write(&call, b"synthetic call").expect("write");
    std::fs::write(&other, b"synthetic talk").expect("write");
    for skipped in [
        watched.join("notes.txt"),
        watched.join(".hidden.mp3"),
        watched.join("call.mp3.part"),
        watched.join("call.mp3.tmp"),
        watched.join("call.mp3.crdownload"),
    ] {
        std::fs::write(skipped, b"synthetic").expect("write");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&call, watched.join("link.mp3")).expect("symlink");

    let db = Database::open_in_memory().expect("open db");
    service::save_import_folder(&db, Some(watched.to_string_lossy().into_owned()))
        .expect("save folder");
    let gate = watch::ScanGate::new();
    let now = future_now(20_000);

    let result = service::scan_import_folder(&db, &now, &gate).expect("scan");
    assert!(result.dir_available);
    assert!(result.dir_error.is_none());
    assert_eq!(result.new_count, 2);
    let names: Vec<&str> = result
        .candidates
        .iter()
        .map(|candidate| candidate.file_name.as_str())
        .collect();
    assert_eq!(names, vec!["call.mp3", "talk.WAV"]);
    for candidate in &result.candidates {
        assert_eq!(candidate.fingerprint.len(), 64);
        assert!(candidate.fingerprint.chars().all(|c| c.is_ascii_hexdigit()));
    }
    let call_candidate = result
        .candidates
        .iter()
        .find(|candidate| candidate.file_name == "call.mp3")
        .expect("call");
    let call_fingerprint = call_candidate.fingerprint.clone();
    let talk_candidate = result
        .candidates
        .iter()
        .find(|candidate| candidate.file_name == "talk.WAV")
        .expect("talk");
    let talk_fingerprint = talk_candidate.fingerprint.clone();

    // A second scan keeps one row per content and does not duplicate.
    let repeated = service::scan_import_folder(&db, &now, &gate).expect("rescan");
    assert_eq!(repeated.new_count, 2);

    // Renaming keeps the fingerprint and refreshes the name.
    std::fs::rename(&call, watched.join("renamed.mp3")).expect("rename");
    let renamed = service::scan_import_folder(&db, &now, &gate).expect("rename scan");
    assert_eq!(renamed.new_count, 2);
    let renamed_candidate = renamed
        .candidates
        .iter()
        .find(|candidate| candidate.fingerprint == call_fingerprint)
        .expect("renamed candidate");
    assert_eq!(renamed_candidate.file_name, "renamed.mp3");

    // A removed file is not a candidate and its pending row is pruned so the
    // settings counter cannot disagree with the incoming list.
    std::fs::remove_file(&other).expect("remove");
    let after_remove = service::scan_import_folder(&db, &now, &gate).expect("scan");
    assert_eq!(after_remove.new_count, 1);
    assert_eq!(after_remove.candidates[0].fingerprint, call_fingerprint);
    let removed_row = db
        .with_conn(|conn| WatchedFilesRepo::find_by_fingerprint(conn, &talk_fingerprint))
        .expect("find");
    assert!(removed_row.is_none());
    let pending = db
        .with_conn(|conn| WatchedFilesRepo::count_new(conn))
        .expect("count");
    assert_eq!(pending, 1);

    // A file whose content changed is offered under a new fingerprint; the
    // stale pending row is gone and the counter stays in sync.
    std::fs::write(watched.join("renamed.mp3"), b"changed content").expect("rewrite");
    let after_change = service::scan_import_folder(&db, &now, &gate).expect("changed scan");
    assert_eq!(after_change.new_count, 1);
    let changed_fingerprint = after_change.candidates[0].fingerprint.clone();
    assert_ne!(changed_fingerprint, call_fingerprint);
    let stale = db
        .with_conn(|conn| WatchedFilesRepo::find_by_fingerprint(conn, &call_fingerprint))
        .expect("find");
    assert!(stale.is_none());
    assert_eq!(
        db.with_conn(|conn| WatchedFilesRepo::count_new(conn))
            .expect("count"),
        1
    );

    // Overlapping scans never stack: the gate reports the stored snapshot.
    let guard = gate.try_begin().expect("guard");
    let snapshot = service::scan_import_folder(&db, &now, &gate).expect("snapshot");
    assert!(snapshot.dir_available);
    drop(guard);

    // A folder that disappears yields a safe code and no candidates.
    std::fs::remove_dir_all(&watched).expect("remove dir");
    let missing = service::scan_import_folder(&db, &now, &gate).expect("missing");
    assert!(!missing.dir_available);
    assert_eq!(missing.dir_error.as_deref(), Some("import_dir_missing"));
    assert!(missing.candidates.is_empty());
    assert_eq!(missing.new_count, 0);
}

#[test]
fn import_from_watch_imports_and_starts_processing() {
    if !tools_available() {
        eprintln!("skipping ffmpeg integration test: tools are not available");
        return;
    }
    let directory = tempfile::tempdir().expect("tempdir");
    let watched = directory.path().join("watched");
    std::fs::create_dir(&watched).expect("watched dir");
    write_synthetic_wav(&watched.join("first.wav"));
    let db = Database::open_in_memory().expect("open db");
    let importer = AudioImporter::new(directory.path().join("appdata"));
    service::save_import_folder(&db, Some(watched.to_string_lossy().into_owned()))
        .expect("save folder");
    let gate = watch::ScanGate::new();
    let now = future_now(20_000);

    let scanned = service::scan_import_folder(&db, &now, &gate).expect("scan");
    assert_eq!(scanned.new_count, 1);
    let fingerprint = scanned.candidates[0].fingerprint.clone();

    let detail = service::import_from_watch(
        &db,
        &importer,
        runtime(true, true),
        &fingerprint,
        false,
        &now,
    )
    .expect("import");
    let meeting_id = detail.meeting.id.clone();
    assert!(meeting_id.starts_with("mtg_"));
    assert_eq!(detail.meeting.status, MeetingStatus::Imported);
    assert!(detail.job.is_none());
    let stored = db
        .with_conn(|conn| WatchedFilesRepo::find_by_fingerprint(conn, &fingerprint))
        .expect("find")
        .expect("row");
    assert_eq!(stored.status, WatchedStatus::Imported);
    assert_eq!(stored.meeting_id.as_deref(), Some(meeting_id.as_str()));

    // Re-importing the same fingerprint never creates a duplicate meeting.
    let error = service::import_from_watch(
        &db,
        &importer,
        runtime(true, true),
        &fingerprint,
        false,
        &now,
    )
    .expect_err("repeat");
    assert_eq!(error.code, UiErrorCode::WatchFileNotNew);
    let count = db
        .with_conn(|conn| MeetingsRepo::list(conn))
        .expect("list")
        .len();
    assert_eq!(count, 1);

    // A second file with start = true imports and queues the pipeline job.
    write_distinct_wav(&watched.join("second.wav"), 0x01);
    let scanned = service::scan_import_folder(&db, &now, &gate).expect("rescan");
    assert_eq!(scanned.new_count, 1);
    let second = scanned.candidates[0].fingerprint.clone();
    let started =
        service::import_from_watch(&db, &importer, runtime(true, true), &second, true, &now)
            .expect("start");
    assert!(started.job.is_some(), "start = true queues a job");
    assert!(started.job.expect("job").active);

    // A third file cannot start without ready runtime, stays `new`, no meeting.
    write_distinct_wav(&watched.join("third.wav"), 0x02);
    let scanned = service::scan_import_folder(&db, &now, &gate).expect("rescan");
    assert_eq!(scanned.new_count, 1);
    let third = scanned.candidates[0].fingerprint.clone();
    let error =
        service::import_from_watch(&db, &importer, runtime(false, true), &third, true, &now)
            .expect_err("not configured");
    assert_eq!(error.code, UiErrorCode::AsrNotConfigured);
    let stored = db
        .with_conn(|conn| WatchedFilesRepo::find_by_fingerprint(conn, &third))
        .expect("find")
        .expect("row");
    assert_eq!(stored.status, WatchedStatus::New);
    assert_eq!(
        db.with_conn(|conn| MeetingsRepo::list(conn))
            .expect("list")
            .len(),
        2
    );
}

#[test]
fn import_from_watch_rejects_changed_outside_and_missing_files() {
    let directory = tempfile::tempdir().expect("tempdir");
    let watched = directory.path().join("watched");
    std::fs::create_dir(&watched).expect("watched dir");
    let outside_dir = tempfile::tempdir().expect("outside");
    let file = watched.join("call.mp3");
    std::fs::write(&file, b"synthetic call").expect("write");
    let db = Database::open_in_memory().expect("open db");
    let importer = AudioImporter::new(directory.path().join("appdata"));
    service::save_import_folder(&db, Some(watched.to_string_lossy().into_owned()))
        .expect("save folder");
    let gate = watch::ScanGate::new();
    let now = future_now(20_000);
    let scanned = service::scan_import_folder(&db, &now, &gate).expect("scan");
    let fingerprint = scanned.candidates[0].fingerprint.clone();

    // File changed between scan and import.
    std::fs::write(&file, b"synthetic call changed").expect("write");
    let error = service::import_from_watch(
        &db,
        &importer,
        runtime(true, true),
        &fingerprint,
        false,
        &now,
    )
    .expect_err("changed");
    assert_eq!(error.code, UiErrorCode::WatchFileChanged);
    let stored = db
        .with_conn(|conn| WatchedFilesRepo::find_by_fingerprint(conn, &fingerprint))
        .expect("find")
        .expect("row");
    assert_eq!(stored.status, WatchedStatus::New);

    // A stored path outside the watched folder is rejected.
    let outside = outside_dir.path().join("outside.mp3");
    std::fs::write(&outside, b"synthetic outside").expect("write");
    let outside_fingerprint = watch::fingerprint(&outside).expect("fingerprint");
    db.with_conn(|conn| {
        WatchedFilesRepo::upsert(
            conn,
            &WatchedFileInput {
                fingerprint: outside_fingerprint.clone(),
                file_name: "outside.mp3".to_string(),
                path: outside.to_string_lossy().into_owned(),
                size_bytes: 17,
                modified_at: now.clone(),
            },
            &now,
        )
    })
    .expect("upsert outside");
    let error = service::import_from_watch(
        &db,
        &importer,
        runtime(true, true),
        &outside_fingerprint,
        false,
        &now,
    )
    .expect_err("outside");
    assert_eq!(error.code, UiErrorCode::WatchFileOutsideFolder);
    let serialized = serde_json::to_string(&error).expect("error");
    assert!(!serialized.contains(&outside_dir.path().to_string_lossy().to_string()));

    // A symlink in place of the stored file is rejected.
    #[cfg(unix)]
    {
        let link_fingerprint = "link-fingerprint".to_string();
        let link = watched.join("link.mp3");
        std::os::unix::fs::symlink(&file, &link).expect("symlink");
        db.with_conn(|conn| {
            WatchedFilesRepo::upsert(
                conn,
                &WatchedFileInput {
                    fingerprint: link_fingerprint.clone(),
                    file_name: "link.mp3".to_string(),
                    path: link.to_string_lossy().into_owned(),
                    size_bytes: 1,
                    modified_at: now.clone(),
                },
                &now,
            )
        })
        .expect("upsert link");
        let error = service::import_from_watch(
            &db,
            &importer,
            runtime(true, true),
            &link_fingerprint,
            false,
            &now,
        )
        .expect_err("symlink");
        assert_eq!(error.code, UiErrorCode::SourceNotFile);
    }

    // A deleted file maps to a safe source code.
    std::fs::remove_file(&file).expect("remove");
    let error = service::import_from_watch(
        &db,
        &importer,
        runtime(true, true),
        &fingerprint,
        false,
        &now,
    )
    .expect_err("missing");
    assert_eq!(error.code, UiErrorCode::SourceNotFound);

    // An unknown fingerprint maps to a safe source code too.
    let error = service::import_from_watch(
        &db,
        &importer,
        runtime(true, true),
        "unknown-fingerprint",
        false,
        &now,
    )
    .expect_err("unknown");
    assert_eq!(error.code, UiErrorCode::SourceNotFound);
}

#[test]
fn ignore_watched_file_marks_ignored_and_keeps_row() {
    let directory = tempfile::tempdir().expect("tempdir");
    let watched = directory.path().join("watched");
    std::fs::create_dir(&watched).expect("watched dir");
    let file = watched.join("call.mp3");
    std::fs::write(&file, b"synthetic call").expect("write");
    let db = Database::open_in_memory().expect("open db");
    service::save_import_folder(&db, Some(watched.to_string_lossy().into_owned()))
        .expect("save folder");
    let gate = watch::ScanGate::new();
    let now = future_now(20_000);
    let scanned = service::scan_import_folder(&db, &now, &gate).expect("scan");
    let fingerprint = scanned.candidates[0].fingerprint.clone();

    service::ignore_watched_file(&db, &fingerprint, &now).expect("ignore");
    let stored = db
        .with_conn(|conn| WatchedFilesRepo::find_by_fingerprint(conn, &fingerprint))
        .expect("find")
        .expect("row");
    assert_eq!(stored.status, WatchedStatus::Ignored);

    // Repeated skip is idempotent and the file is not offered again.
    service::ignore_watched_file(&db, &fingerprint, &now).expect("ignore again");
    let rescan = service::scan_import_folder(&db, &now, &gate).expect("rescan");
    assert!(rescan.candidates.is_empty());
    assert_eq!(rescan.new_count, 0);

    let error =
        service::ignore_watched_file(&db, "unknown-fingerprint", &now).expect_err("unknown");
    assert_eq!(error.code, UiErrorCode::SourceNotFound);

    // An imported fingerprint cannot be skipped.
    create_meeting(&db, new_meeting(MEETING, AT, MeetingStatus::Imported, None));
    let imported_fingerprint = "imported-fingerprint".to_string();
    db.with_conn(|conn| {
        WatchedFilesRepo::upsert(
            conn,
            &WatchedFileInput {
                fingerprint: imported_fingerprint.clone(),
                file_name: "imported.mp3".to_string(),
                path: "/synthetic/imported.mp3".to_string(),
                size_bytes: 1,
                modified_at: now.clone(),
            },
            &now,
        )?;
        WatchedFilesRepo::mark_imported(conn, &imported_fingerprint, MEETING, &now)?;
        Ok(())
    })
    .expect("imported row");
    let error =
        service::ignore_watched_file(&db, &imported_fingerprint, &now).expect_err("imported");
    assert_eq!(error.code, UiErrorCode::WatchFileNotNew);
}

#[test]
fn watch_errors_map_to_stable_codes() {
    for (error, code) in [
        (watch::WatchError::DirMissing, UiErrorCode::ImportDirMissing),
        (
            watch::WatchError::DirUnreadable,
            UiErrorCode::ImportDirUnreadable,
        ),
        (watch::WatchError::FileMissing, UiErrorCode::SourceNotFound),
        (
            watch::WatchError::FileNotRegular,
            UiErrorCode::SourceNotFile,
        ),
        (
            watch::WatchError::FileChanged,
            UiErrorCode::WatchFileChanged,
        ),
        (
            watch::WatchError::FileOutsideFolder,
            UiErrorCode::WatchFileOutsideFolder,
        ),
        (watch::WatchError::FileNotNew, UiErrorCode::WatchFileNotNew),
        (
            watch::WatchError::Io(std::io::Error::other("synthetic")),
            UiErrorCode::InternalError,
        ),
    ] {
        assert_eq!(UiError::from_watch(error).code, code);
    }
    assert_eq!(
        UiError::new(UiErrorCode::WatchFileChanged).code_string(),
        "watch_file_changed"
    );
}
