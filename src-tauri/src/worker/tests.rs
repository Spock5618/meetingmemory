use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::asr::Transcription;
use crate::db::Database;
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{Meeting, MeetingStatus, TimeRange, Word};
use crate::diarize::{Cluster, Diarization, DiarizationModel, DiarizationStats, Turn};
use crate::queue::{PipelineError, PipelineExecutor, RetryPolicy, RunOutcome, enqueue};

use super::{RetentionSchedule, run_iteration};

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
