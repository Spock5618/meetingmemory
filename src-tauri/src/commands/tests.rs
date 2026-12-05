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
    HistoryAction, HistoryActor, JobStatus, LinkSource, MeetingStatus, SpeakerLinkEventDraft,
    SpeakerStatus, TimeRange, Word,
};
use crate::db::people::{NewPerson, PeopleRepo};
use crate::db::segments::{NewSegment, SegmentsRepo};
use crate::db::settings::SettingsRepo;
use crate::queue;

use super::dto::RuntimeStatus;
use super::error::{UiError, UiErrorCode};
use super::service;

const AT: &str = "2026-12-05T00:00:00Z";
const LATER: &str = "2026-12-05T00:00:30Z";
const MEETING: &str = "meeting_01";

fn runtime(asr: bool, diarizer: bool) -> RuntimeStatus {
    RuntimeStatus {
        asr_configured: asr,
        diarizer_configured: diarizer,
        audio_retention_days: 7,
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
        embedding,
        model: "synthetic".to_string(),
        model_version: "1".to_string(),
        quality: 0.9,
        created_at: AT.to_string(),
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
        }],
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
    let status = service::runtime_status(&db, false, true).expect("status");
    assert!(!status.asr_configured);
    assert!(status.diarizer_configured);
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
        service::runtime_status(&db, true, true)
            .expect("status")
            .audio_retention_days,
        0
    );
}

#[test]
fn ui_error_serializes_only_the_code() {
    let value = serde_json::to_value(UiError::new(UiErrorCode::SourceNotFound)).expect("serialize");
    assert_eq!(value, json!({ "code": "source_not_found" }));
    let text = value.to_string();
    assert!(!text.contains('/'));
    assert!(!text.contains("meeting"));
}
