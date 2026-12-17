use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::asr::Transcription;
use crate::db::Database;
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{Meeting, MeetingStatus, TimeRange, Word};
use crate::db::settings::{ExportSettings, SettingsRepo};
use crate::diarize::{Cluster, Diarization, DiarizationModel, DiarizationStats, Turn};
use crate::queue::{PipelineError, PipelineExecutor, RetryPolicy, RunOutcome, enqueue};
use crate::retention::{RetentionMode, save as save_retention};

use super::{RetentionSchedule, after_success, run_iteration};

const AT: &str = "2026-12-05T00:00:00Z";
const MEETING: &str = "meeting_01";

struct FakeExecutor;

impl PipelineExecutor for FakeExecutor {
    fn transcribe(
        &self,
        _meeting: &Meeting,
        _audio: &Path,
    ) -> Result<Transcription, PipelineError> {
        Ok(Transcription {
            text: "hello".to_string(),
            language: Some("en".to_string()),
            duration_ms: Some(1_000),
            words: vec![Word {
                text: "hello".to_string(),
                start_ms: 100,
                end_ms: 500,
                confidence: None,
                speakers: Vec::new(),
            }],
            segments: Vec::new(),
            provider: "synthetic-asr".to_string(),
            model: "synthetic-asr-model".to_string(),
            word_timestamps: true,
        })
    }

    fn diarize(&self, _meeting: &Meeting, _audio: &Path) -> Result<Diarization, PipelineError> {
        Ok(Diarization {
            duration_ms: 1_000,
            turns: vec![Turn {
                start_ms: 0,
                end_ms: 1_000,
                local_label: "SPK_00".to_string(),
            }],
            clusters: vec![Cluster {
                local_label: "SPK_00".to_string(),
                turns: vec![TimeRange {
                    start_ms: 0,
                    end_ms: 1_000,
                }],
                speech_ms: 1_000,
                embedding: vec![1.0, 0.0],
                dim: 2,
                quality: 0.9,
                samples: 1,
                exclusive_turns: Vec::new(),
                active_turns: Vec::new(),
            }],
            model: DiarizationModel {
                segmentation_model: "synthetic-segmentation".to_string(),
                embedding_model: "synthetic-embedding".to_string(),
                model_version: "1".to_string(),
                dim: 2,
            },
            stats: DiarizationStats {
                duration_ms: 1_000,
                segments: 1,
                clusters: 1,
                segmentation_ms: 0,
                clustering_ms: 0,
                total_ms: 0,
            },
        })
    }
}

fn database_with_meeting(audio_path: Option<&str>) -> Database {
    let db = Database::open_in_memory().expect("open db");
    db.with_conn(|conn| {
        MeetingsRepo::create(
            conn,
            &NewMeeting {
                id: MEETING.to_string(),
                title: Some("Synthetic sync".to_string()),
                started_at: AT.to_string(),
                duration_ms: 1_000,
                status: MeetingStatus::Imported,
                language: Some("en".to_string()),
                asr_provider: None,
                asr_model: None,
                audio_path: audio_path.map(str::to_string),
                audio_delete_after: None,
            },
        )
    })
    .expect("meeting");
    db
}

#[test]
fn idle_on_empty_queue() {
    let db = Database::open_in_memory().expect("open db");
    let outcome =
        run_iteration(&db, &FakeExecutor, AT, RetryPolicy::default()).expect("run iteration");
    assert_eq!(outcome, RunOutcome::Idle);
}

#[test]
fn processes_pending_job_and_then_idles() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio = directory.path().join("normalized.wav");
    fs::write(&audio, b"synthetic wav placeholder").expect("write audio");
    let audio_path = audio.to_string_lossy().into_owned();
    let db = database_with_meeting(Some(&audio_path));
    enqueue(&db, MEETING, AT).expect("enqueue");

    let outcome =
        run_iteration(&db, &FakeExecutor, AT, RetryPolicy::default()).expect("run iteration");
    assert!(matches!(outcome, RunOutcome::Completed { .. }));

    let meeting = db
        .with_conn(|conn| MeetingsRepo::get(conn, MEETING))
        .expect("lookup")
        .expect("meeting");
    assert_eq!(meeting.status, MeetingStatus::Ready);

    let second =
        run_iteration(&db, &FakeExecutor, AT, RetryPolicy::default()).expect("second iteration");
    assert_eq!(second, RunOutcome::Idle);
}

#[test]
fn retention_schedule_fires_once_per_interval() {
    let interval = Duration::from_secs(6 * 60 * 60);
    let mut schedule = RetentionSchedule::new(interval);
    let now = Instant::now();
    assert!(!schedule.take_due(now));
    assert!(schedule.take_due(now + interval + Duration::from_secs(1)));
    assert!(!schedule.take_due(now + interval + Duration::from_secs(2)));
    assert!(schedule.take_due(now + interval * 3));
}

struct FailingExecutor;

impl PipelineExecutor for FailingExecutor {
    fn transcribe(
        &self,
        _meeting: &Meeting,
        _audio: &Path,
    ) -> Result<Transcription, PipelineError> {
        Err(PipelineError::AsrNotConfigured)
    }

    fn diarize(&self, _meeting: &Meeting, _audio: &Path) -> Result<Diarization, PipelineError> {
        Err(PipelineError::DiarizerNotConfigured)
    }
}

fn audio_fixture() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio_dir = directory.path().join("audio");
    fs::create_dir_all(&audio_dir).expect("audio dir");
    let audio = audio_dir.join(format!("{MEETING}.wav"));
    fs::write(&audio, b"synthetic wav placeholder").expect("write audio");
    (directory, audio_dir, audio)
}

#[test]
fn completed_job_auto_exports_and_reports_a_missing_folder_safely() {
    let (_directory, _audio_dir, audio) = audio_fixture();
    let audio_path = audio.to_string_lossy().into_owned();
    let db = database_with_meeting(Some(&audio_path));
    let export_dir = tempfile::tempdir().expect("export dir");
    db.with_conn(|conn| {
        SettingsRepo::set_export_settings(
            conn,
            &ExportSettings {
                directory: Some(export_dir.path().to_string_lossy().into_owned()),
                auto: true,
                locale: "en".to_string(),
            },
        )
    })
    .expect("export settings");
    enqueue(&db, MEETING, AT).expect("enqueue");
    let outcome =
        run_iteration(&db, &FakeExecutor, AT, RetryPolicy::default()).expect("run iteration");
    assert!(matches!(outcome, RunOutcome::Completed { .. }));

    assert!(super::auto_export_after_success(&db, &outcome, AT).is_none());
    let markdown = export_dir
        .path()
        .join("2026-12-05 00-00 — Synthetic sync — meeting_01.md");
    let json = export_dir
        .path()
        .join("2026-12-05 00-00 — Synthetic sync — meeting_01.json");
    assert!(markdown.is_file());
    assert!(json.is_file());
    assert!(fs::read_to_string(&markdown).expect("md").contains("hello"));

    let missing = export_dir.path().join("missing");
    db.with_conn(|conn| {
        SettingsRepo::set_export_settings(
            conn,
            &ExportSettings {
                directory: Some(missing.to_string_lossy().into_owned()),
                auto: true,
                locale: "en".to_string(),
            },
        )
    })
    .expect("missing export settings");
    let failure = super::auto_export_after_success(&db, &outcome, AT).expect("failure");
    assert_eq!(failure.meeting_id, MEETING);
    assert_eq!(failure.code, "export_dir_missing");
    let serialized = serde_json::to_string(&failure).expect("serialize");
    assert!(!serialized.contains(&missing.to_string_lossy().to_string()));
    let meeting = db
        .with_conn(|conn| MeetingsRepo::get(conn, MEETING))
        .expect("lookup")
        .expect("meeting");
    assert_eq!(meeting.status, MeetingStatus::Ready);
}

#[test]
fn completed_job_removes_audio_only_in_after_processing_mode() {
    let (_directory, audio_dir, audio) = audio_fixture();
    let audio_path = audio.to_string_lossy().into_owned();
    let db = database_with_meeting(Some(&audio_path));
    save_retention(&db, RetentionMode::AfterProcessing, 7).expect("retention mode");
    enqueue(&db, MEETING, AT).expect("enqueue");

    let outcome =
        run_iteration(&db, &FakeExecutor, AT, RetryPolicy::default()).expect("run iteration");
    let RunOutcome::Completed { .. } = &outcome else {
        panic!("expected completion");
    };
    assert!(audio.exists());
    after_success(&db, &audio_dir, &outcome);
    assert!(!audio.exists(), "completed run removes full audio");
    db.with_conn(|conn| {
        assert!(
            MeetingsRepo::get(conn, MEETING)?
                .expect("meeting")
                .audio_path
                .is_none()
        );
        Ok(())
    })
    .expect("reference");
}

#[test]
fn completed_job_keeps_audio_in_keep_mode() {
    let (_directory, audio_dir, audio) = audio_fixture();
    let audio_path = audio.to_string_lossy().into_owned();
    let db = database_with_meeting(Some(&audio_path));
    save_retention(&db, RetentionMode::Keep, 7).expect("retention mode");
    enqueue(&db, MEETING, AT).expect("enqueue");

    let outcome =
        run_iteration(&db, &FakeExecutor, AT, RetryPolicy::default()).expect("run iteration");
    assert!(matches!(outcome, RunOutcome::Completed { .. }));
    after_success(&db, &audio_dir, &outcome);
    assert!(audio.exists(), "keep never removes audio");
}

#[test]
fn retried_or_failed_jobs_do_not_remove_audio_in_after_processing_mode() {
    let (_directory, audio_dir, audio) = audio_fixture();
    let audio_path = audio.to_string_lossy().into_owned();
    let db = database_with_meeting(Some(&audio_path));
    save_retention(&db, RetentionMode::AfterProcessing, 7).expect("retention mode");
    enqueue(&db, MEETING, AT).expect("enqueue");

    let outcome =
        run_iteration(&db, &FailingExecutor, AT, RetryPolicy::default()).expect("run iteration");
    assert!(matches!(outcome, RunOutcome::Retried { .. }));
    after_success(&db, &audio_dir, &outcome);
    assert!(
        audio.exists(),
        "a retry must keep audio for the next attempt"
    );
}

#[test]
fn a_deletion_error_does_not_change_the_completed_job() {
    let (_directory, audio_dir, audio) = audio_fixture();
    let audio_path = audio.to_string_lossy().into_owned();
    let db = database_with_meeting(Some(&audio_path));
    save_retention(&db, RetentionMode::AfterProcessing, 7).expect("retention mode");
    enqueue(&db, MEETING, AT).expect("enqueue");

    let outcome =
        run_iteration(&db, &FakeExecutor, AT, RetryPolicy::default()).expect("run iteration");
    // A file where the audio directory should be makes the unlink fail.
    let broken_dir = _directory.path().join("not-a-directory");
    fs::write(&broken_dir, b"synthetic").expect("write file");
    after_success(&db, &broken_dir, &outcome);

    db.with_conn(|conn| {
        let job = conn.query_row(
            "SELECT status FROM jobs WHERE meeting_id = ?1",
            [MEETING],
            |row| row.get::<_, String>(0),
        )?;
        assert_eq!(job, "done");
        Ok(())
    })
    .expect("job stays done");
    assert!(audio.exists(), "the real audio is untouched");
    let _ = audio_dir;
}
