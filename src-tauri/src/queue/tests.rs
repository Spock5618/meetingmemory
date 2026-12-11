use std::cell::Cell;
use std::fs;

use tempfile::TempDir;

use crate::asr::Transcription;
use crate::db::Database;
use crate::db::jobs::{JobUpdate, JobsRepo};
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::{MeetingsRepo, NewMeeting};
use crate::db::models::{
    IdentitySettings, Job, JobStatus, Meeting, MeetingStatus, SpeakerStatus, TimeRange, Word,
};
use crate::db::name_visibility::NameVisibilityRepo;
use crate::db::people::PeopleRepo;
use crate::db::profiles::VoiceProfilesRepo;
use crate::db::segments::SegmentsRepo;
use crate::db::settings::SettingsRepo;
use crate::diarize::{
    Cluster, Diarization, DiarizationModel, DiarizationStats, Turn, UNKNOWN_LABEL,
};
use crate::export::build_export;
use crate::identity::register_diarization;

use super::*;

const AT: &str = "2026-12-05T00:00:00Z";
const LATER: &str = "2026-12-05T00:00:30Z";
const MEETING: &str = "meeting_01";

fn new_meeting(audio_path: Option<&str>) -> NewMeeting {
    new_meeting_with_id(MEETING, audio_path)
}

fn new_meeting_with_id(id: &str, audio_path: Option<&str>) -> NewMeeting {
    NewMeeting {
        id: id.to_string(),
        title: Some("Synthetic sync".to_string()),
        started_at: AT.to_string(),
        duration_ms: 2_000,
        status: MeetingStatus::Imported,
        language: Some("en".to_string()),
        asr_provider: None,
        asr_model: None,
        audio_path: audio_path.map(str::to_string),
        audio_delete_after: None,
    }
}

fn setup_db(audio_path: Option<&str>) -> Database {
    let db = Database::open_in_memory().expect("open db");
    db.with_conn(|conn| MeetingsRepo::create(conn, &new_meeting(audio_path)))
        .expect("meeting");
    // The synthetic clusters below carry one second of speech each. Keep the
    // identity gate from folding them so the pipeline tests exercise the rest
    // of the flow with the same data as before; the gate itself is covered by
    // its own unit tests and `run_next_folds_short_clusters...`.
    set_min_speech_match(&db, 1_000);
    db
}

fn set_min_speech_match(db: &Database, min_speech_match_ms: i64) {
    let settings = IdentitySettings {
        min_speech_match_ms,
        ..IdentitySettings::default()
    };
    db.with_conn(|conn| SettingsRepo::set_identity_settings(conn, &settings))
        .expect("identity settings");
}

fn audio_file(directory: &TempDir) -> String {
    let path = directory.path().join("normalized.wav");
    fs::write(&path, b"synthetic wav placeholder").expect("write audio");
    path.to_string_lossy().into_owned()
}

fn word(text: &str, start_ms: i64, end_ms: i64) -> Word {
    Word {
        text: text.to_string(),
        start_ms,
        end_ms,
        confidence: Some(0.9),
        speakers: Vec::new(),
    }
}

fn transcription() -> Transcription {
    Transcription {
        text: "hello world again".to_string(),
        language: Some("en".to_string()),
        duration_ms: Some(2_000),
        words: vec![
            word("hello", 100, 500),
            word("world", 500, 900),
            word("again", 1_100, 1_500),
        ],
        segments: Vec::new(),
        provider: "synthetic-asr".to_string(),
        model: "synthetic-asr-model".to_string(),
        word_timestamps: true,
    }
}

fn diarization() -> Diarization {
    Diarization {
        duration_ms: 2_000,
        turns: vec![
            Turn {
                start_ms: 0,
                end_ms: 1_000,
                local_label: "SPK_00".to_string(),
            },
            Turn {
                start_ms: 1_000,
                end_ms: 2_000,
                local_label: "SPK_01".to_string(),
            },
        ],
        clusters: vec![
            Cluster {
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
            },
            Cluster {
                local_label: "SPK_01".to_string(),
                turns: vec![TimeRange {
                    start_ms: 1_000,
                    end_ms: 2_000,
                }],
                speech_ms: 1_000,
                embedding: vec![0.0, 1.0],
                dim: 2,
                quality: 0.9,
                samples: 1,
                exclusive_turns: Vec::new(),
                active_turns: Vec::new(),
            },
        ],
        model: DiarizationModel {
            segmentation_model: "synthetic-segmentation".to_string(),
            embedding_model: "synthetic-embedding".to_string(),
            model_version: "1".to_string(),
            dim: 2,
        },
        stats: DiarizationStats {
            duration_ms: 2_000,
            segments: 2,
            clusters: 2,
            segmentation_ms: 0,
            clustering_ms: 0,
            total_ms: 0,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn speaker_cluster(
    label: &str,
    speech_ms: i64,
    start_ms: i64,
    end_ms: i64,
    quality: f64,
    samples: i64,
) -> Cluster {
    Cluster {
        local_label: label.to_string(),
        turns: vec![TimeRange { start_ms, end_ms }],
        speech_ms,
        embedding: vec![1.0, 0.0],
        dim: 2,
        quality,
        samples,
        exclusive_turns: Vec::new(),
        active_turns: Vec::new(),
    }
}

struct FakeExecutor {
    transcription: Transcription,
    diarization: Diarization,
    transcribe_failures: Cell<usize>,
    diarize_failures: Cell<usize>,
    transcribe_calls: Cell<usize>,
    diarize_calls: Cell<usize>,
    failure: &'static str,
}

impl FakeExecutor {
    fn new() -> Self {
        Self {
            transcription: transcription(),
            diarization: diarization(),
            transcribe_failures: Cell::new(0),
            diarize_failures: Cell::new(0),
            transcribe_calls: Cell::new(0),
            diarize_calls: Cell::new(0),
            failure: "synthetic failure",
        }
    }

    fn failing_transcribe(times: usize) -> Self {
        let executor = Self::new();
        executor.transcribe_failures.set(times);
        executor
    }

    fn failing_diarize(times: usize) -> Self {
        let executor = Self::new();
        executor.diarize_failures.set(times);
        executor
    }

    fn with_diarization(mut self, diarization: Diarization) -> Self {
        self.diarization = diarization;
        self
    }
}

impl PipelineExecutor for FakeExecutor {
    fn transcribe(
        &self,
        _meeting: &Meeting,
        _audio: &std::path::Path,
    ) -> Result<Transcription, PipelineError> {
        self.transcribe_calls.set(self.transcribe_calls.get() + 1);
        if self.transcribe_failures.get() > 0 {
            self.transcribe_failures
                .set(self.transcribe_failures.get() - 1);
            return Err(PipelineError::Executor(self.failure.to_string()));
        }
        Ok(self.transcription.clone())
    }

    fn diarize(
        &self,
        _meeting: &Meeting,
        _audio: &std::path::Path,
    ) -> Result<Diarization, PipelineError> {
        self.diarize_calls.set(self.diarize_calls.get() + 1);
        if self.diarize_failures.get() > 0 {
            self.diarize_failures.set(self.diarize_failures.get() - 1);
            return Err(PipelineError::Executor(self.failure.to_string()));
        }
        Ok(self.diarization.clone())
    }
}

struct CancellingExecutor<'a> {
    db: &'a Database,
    job_id: i64,
    transcription: Transcription,
    diarization: Diarization,
}

impl PipelineExecutor for CancellingExecutor<'_> {
    fn transcribe(
        &self,
        _meeting: &Meeting,
        _audio: &std::path::Path,
    ) -> Result<Transcription, PipelineError> {
        cancel(self.db, self.job_id, AT)?;
        Ok(self.transcription.clone())
    }

    fn diarize(
        &self,
        _meeting: &Meeting,
        _audio: &std::path::Path,
    ) -> Result<Diarization, PipelineError> {
        Ok(self.diarization.clone())
    }
}

fn only_job(db: &Database) -> Job {
    db.with_conn(|conn| JobsRepo::list_by_meeting(conn, MEETING))
        .expect("list jobs")
        .pop()
        .expect("job")
}

fn meeting(db: &Database) -> Meeting {
    db.with_conn(|conn| MeetingsRepo::get(conn, MEETING))
        .expect("meeting lookup")
        .expect("meeting")
}

fn update_job(db: &Database, job_id: i64, status: JobStatus, attempts: i64) {
    db.with_conn(|conn| {
        JobsRepo::update(
            conn,
            job_id,
            &JobUpdate {
                status,
                progress: 0.5,
                error: None,
                attempts,
                next_retry_at: None,
                updated_at: AT.to_string(),
            },
        )
    })
    .expect("update job");
}

// ---------------------------------------------------------------------------
// Policy and progress
// ---------------------------------------------------------------------------

#[test]
fn stage_progress_is_monotonic() {
    let stages = [
        PipelineStage::Preparing,
        PipelineStage::Transcribing,
        PipelineStage::Diarizing,
        PipelineStage::Matching,
        PipelineStage::Aligning,
    ];
    for pair in stages.windows(2) {
        assert!(pair[0].progress() < pair[1].progress());
    }
    assert_eq!(PipelineStage::Preparing.progress(), 0.0);
    assert!(PipelineStage::Aligning.progress() <= 1.0);
    assert_eq!(PipelineStage::Matching.as_str(), "matching");
}

#[test]
fn retry_policy_backoff_is_exponential_and_capped() {
    let policy = RetryPolicy {
        max_attempts: 5,
        base_delay_ms: 30_000,
        max_delay_ms: 90_000,
    };
    policy.validate().expect("valid");
    assert_eq!(policy.delay_ms(1), 30_000);
    assert_eq!(policy.delay_ms(2), 60_000);
    assert_eq!(policy.delay_ms(3), 90_000);
    assert_eq!(policy.delay_ms(30), 90_000);
}

#[test]
fn invalid_retry_policy_is_rejected() {
    for policy in [
        RetryPolicy {
            max_attempts: 0,
            ..RetryPolicy::default()
        },
        RetryPolicy {
            base_delay_ms: -1,
            ..RetryPolicy::default()
        },
        RetryPolicy {
            base_delay_ms: 10,
            max_delay_ms: 1,
            ..RetryPolicy::default()
        },
    ] {
        assert!(policy.validate().is_err());
    }
}

// ---------------------------------------------------------------------------
// Lifecycle
// ---------------------------------------------------------------------------

#[test]
fn enqueue_creates_pending_job_and_rejects_duplicates() {
    let db = setup_db(None);
    let job = enqueue(&db, MEETING, AT).expect("enqueue");
    assert_eq!(job.status, JobStatus::Pending);
    assert_eq!(job.job_type, JOB_TYPE_PIPELINE);
    assert_eq!(job.progress, 0.0);
    assert_eq!(job.attempts, 0);

    let duplicate = enqueue(&db, MEETING, AT).expect_err("duplicate");
    assert!(matches!(duplicate, QueueError::JobAlreadyActive(_)));

    assert!(matches!(
        enqueue(&db, "meeting_missing", AT),
        Err(QueueError::MeetingNotFound(_))
    ));
    assert!(matches!(
        enqueue(&db, MEETING, "not-a-timestamp"),
        Err(QueueError::InvalidTimestamp)
    ));

    cancel(&db, job.id, AT).expect("cancel");
    assert!(enqueue(&db, MEETING, AT).is_ok());
}

#[test]
fn ready_and_processing_meetings_cannot_be_enqueued() {
    let db = setup_db(None);
    db.with_conn(|conn| {
        MeetingsRepo::update_status(conn, MEETING, MeetingStatus::Ready)?;
        Ok(())
    })
    .expect("ready");
    assert!(matches!(
        enqueue(&db, MEETING, AT),
        Err(QueueError::MeetingNotEnqueueable("ready"))
    ));

    db.with_conn(|conn| {
        MeetingsRepo::update_status(conn, MEETING, MeetingStatus::Processing)?;
        Ok(())
    })
    .expect("processing");
    assert!(matches!(
        enqueue(&db, MEETING, AT),
        Err(QueueError::MeetingNotEnqueueable("processing"))
    ));
}

#[test]
fn claim_sets_running_and_marks_meeting_processing() {
    let db = setup_db(None);
    let job = enqueue(&db, MEETING, AT).expect("enqueue");

    let claimed = claim_next(&db, AT, RetryPolicy::default())
        .expect("claim")
        .expect("job");
    assert_eq!(claimed.id, job.id);
    assert_eq!(claimed.status, JobStatus::Running);
    assert_eq!(claimed.attempts, 1);
    assert_eq!(meeting(&db).status, MeetingStatus::Processing);

    assert!(
        claim_next(&db, AT, RetryPolicy::default())
            .expect("second claim")
            .is_none()
    );
}

#[test]
fn stages_advance_progress_and_reject_regression() {
    let db = setup_db(None);
    let job = enqueue(&db, MEETING, AT).expect("enqueue");
    claim_next(&db, AT, RetryPolicy::default())
        .expect("claim")
        .expect("job");

    let job = stage(&db, job.id, PipelineStage::Preparing, AT).expect("preparing");
    assert_eq!(job.progress, 0.0);
    let job = stage(&db, job.id, PipelineStage::Diarizing, AT).expect("diarizing");
    assert_eq!(job.progress, 0.45);

    let error = stage(&db, job.id, PipelineStage::Transcribing, AT).expect_err("regression");
    assert!(matches!(error, QueueError::ProgressRegression));

    let job = stage(&db, job.id, PipelineStage::Aligning, AT).expect("aligning");
    let job = complete(&db, job.id, AT).expect("complete");
    assert_eq!(job.status, JobStatus::Done);
    assert_eq!(job.progress, 1.0);
    assert_eq!(meeting(&db).status, MeetingStatus::Ready);
}

#[test]
fn cancel_returns_meeting_to_imported_and_stops_stages() {
    let db = setup_db(None);
    let job = enqueue(&db, MEETING, AT).expect("enqueue");
    claim_next(&db, AT, RetryPolicy::default())
        .expect("claim")
        .expect("job");

    let job = cancel(&db, job.id, AT).expect("cancel");
    assert_eq!(job.status, JobStatus::Cancelled);
    assert!(job.next_retry_at.is_none());
    assert_eq!(meeting(&db).status, MeetingStatus::Imported);
    assert!(matches!(
        stage(&db, job.id, PipelineStage::Matching, AT),
        Err(QueueError::JobCancelled(_))
    ));
    assert!(matches!(
        cancel(&db, job.id, AT),
        Err(QueueError::JobNotCancellable { .. })
    ));
}

#[test]
fn fail_schedules_retry_then_exhausts_attempts() {
    let db = setup_db(None);
    let policy = RetryPolicy::default();
    enqueue(&db, MEETING, AT).expect("enqueue");

    let mut current = claim_next(&db, AT, policy).expect("claim").expect("job");
    let outcome = fail(&db, current.id, "synthetic failure", AT, policy).expect("fail");
    match outcome {
        FailureOutcome::Retry { job, next_retry_at } => {
            current = job;
            assert_eq!(next_retry_at, LATER);
        }
        FailureOutcome::Exhausted { .. } => panic!("first failure must retry"),
    }
    assert_eq!(current.status, JobStatus::Failed);
    assert_eq!(current.attempts, 1);
    assert_eq!(current.next_retry_at.as_deref(), Some(LATER));
    assert_eq!(meeting(&db).status, MeetingStatus::Processing);
    assert!(claim_next(&db, AT, policy).expect("early claim").is_none());

    let mut now = LATER.to_string();
    for attempt in 2..=DEFAULT_MAX_ATTEMPTS {
        let job = claim_next(&db, &now, policy)
            .expect("claim retry")
            .expect("job");
        assert_eq!(job.attempts, attempt);
        let outcome = fail(&db, job.id, "synthetic failure", &now, policy).expect("fail");
        match outcome {
            FailureOutcome::Retry { job, next_retry_at } => {
                assert!(next_retry_at > now);
                current = job;
                now = next_retry_at;
            }
            FailureOutcome::Exhausted { job } => {
                current = job;
            }
        }
    }

    assert_eq!(current.status, JobStatus::Failed);
    assert_eq!(current.attempts, DEFAULT_MAX_ATTEMPTS);
    assert!(current.next_retry_at.is_none());
    assert_eq!(meeting(&db).status, MeetingStatus::Failed);
}

#[test]
fn fail_sanitizes_control_characters_and_length() {
    let db = setup_db(None);
    let policy = RetryPolicy::default();
    let job = enqueue(&db, MEETING, AT).expect("enqueue");
    claim_next(&db, AT, policy).expect("claim").expect("job");

    let message = format!("bad\nthing{}", "x".repeat(1_000));
    fail(&db, job.id, &message, AT, policy).expect("fail");
    let stored = only_job(&db);
    let error = stored.error.expect("error");
    assert!(!error.contains('\n'));
    assert!(error.len() <= 500);
}

#[test]
fn recover_interrupted_requeues_running_jobs() {
    let db = setup_db(None);
    let policy = RetryPolicy::default();
    let job = enqueue(&db, MEETING, AT).expect("enqueue");
    claim_next(&db, AT, policy).expect("claim").expect("job");

    let recovered = recover_interrupted(&db, LATER, policy).expect("recover");
    assert_eq!(recovered, 1);
    let stored = only_job(&db);
    assert_eq!(stored.status, JobStatus::Failed);
    assert_eq!(stored.next_retry_at.as_deref(), Some(LATER));
    assert!(stored.error.as_deref().unwrap().contains("interrupted"));
    assert_eq!(meeting(&db).status, MeetingStatus::Processing);

    let claimed = claim_next(&db, LATER, policy)
        .expect("claim recovered")
        .expect("job");
    assert_eq!(claimed.id, job.id);
    assert_eq!(claimed.attempts, 2);
}

#[test]
fn recover_exhausted_running_job_fails_meeting() {
    let db = setup_db(None);
    let job = enqueue(&db, MEETING, AT).expect("enqueue");
    update_job(&db, job.id, JobStatus::Running, DEFAULT_MAX_ATTEMPTS);

    let recovered = recover_interrupted(&db, AT, RetryPolicy::default()).expect("recover");
    assert_eq!(recovered, 1);
    let stored = only_job(&db);
    assert_eq!(stored.status, JobStatus::Failed);
    assert!(stored.next_retry_at.is_none());
    assert_eq!(meeting(&db).status, MeetingStatus::Failed);
}

// ---------------------------------------------------------------------------
// Pipeline execution
// ---------------------------------------------------------------------------

#[test]
fn run_next_completes_the_pipeline_and_persists_segments() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio = audio_file(&directory);
    let db = setup_db(Some(&audio));
    enqueue(&db, MEETING, AT).expect("enqueue");

    let executor = FakeExecutor::new();
    let outcome = run_next(&db, &executor, AT, RetryPolicy::default()).expect("run");
    let output = match outcome {
        RunOutcome::Completed { job, output } => {
            assert_eq!(job.status, JobStatus::Done);
            assert_eq!(job.progress, 1.0);
            output
        }
        other => panic!("unexpected outcome: {other:?}"),
    };
    assert_eq!(output.segments, 2);
    assert_eq!(output.registration.expect("registration").clusters, 2);
    assert_eq!(executor.transcribe_calls.get(), 1);
    assert_eq!(executor.diarize_calls.get(), 1);

    let meeting = meeting(&db);
    assert_eq!(meeting.status, MeetingStatus::Ready);
    assert_eq!(meeting.asr_provider.as_deref(), Some("synthetic-asr"));
    assert_eq!(meeting.asr_model.as_deref(), Some("synthetic-asr-model"));
    assert_eq!(
        meeting.diarization_model.as_deref(),
        Some("synthetic-segmentation")
    );
    assert_eq!(meeting.diarization_version.as_deref(), Some("1"));

    let segments = db
        .with_conn(|conn| SegmentsRepo::list_by_meeting(conn, MEETING))
        .expect("segments");
    assert_eq!(segments.len(), 2);
    assert_eq!(segments[0].local_label, "SPK_00");
    assert_eq!(segments[0].text, "hello world");
    assert_eq!(segments[1].local_label, "SPK_01");
    assert_eq!(segments[1].text, "again");

    let clusters = db
        .with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, MEETING))
        .expect("clusters");
    assert_eq!(clusters.len(), 2);
}

#[test]
fn reprocess_clears_previous_clusters_and_applies_the_current_gate() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio = audio_file(&directory);
    let db = setup_db(Some(&audio));

    set_min_speech_match(&db, 0);
    enqueue(&db, MEETING, AT).expect("enqueue");
    run_next(&db, &FakeExecutor::new(), AT, RetryPolicy::default()).expect("first run");
    let before = db
        .with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, MEETING))
        .expect("clusters");
    assert_eq!(before.len(), 2);
    assert_eq!(meeting(&db).status, MeetingStatus::Ready);

    set_min_speech_match(&db, 10_000);
    let job = reprocess(&db, MEETING, AT, None).expect("reprocess");
    assert_eq!(job.status, JobStatus::Pending);
    assert!(
        db.with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, MEETING))
            .expect("clusters")
            .is_empty(),
        "reprocess must clear even old clusters"
    );

    let mut custom = diarization();
    custom.clusters[0].speech_ms = 12_000;
    custom.clusters[1].speech_ms = 9_999;
    let outcome = run_next(
        &db,
        &FakeExecutor::new().with_diarization(custom),
        AT,
        RetryPolicy::default(),
    )
    .expect("second run");
    match outcome {
        RunOutcome::Completed { .. } => {}
        other => panic!("unexpected outcome: {other:?}"),
    }

    let clusters = db
        .with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, MEETING))
        .expect("clusters");
    assert_eq!(clusters.len(), 2);
    assert!(
        clusters
            .iter()
            .any(|cluster| cluster.local_label == UNKNOWN_LABEL),
        "the current UX-001 gate must fold the short cluster"
    );
}

#[test]
fn reprocess_keeps_hidden_name_rows() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio = audio_file(&directory);
    let db = setup_db(Some(&audio));
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO people (id, display_name, aliases_json, created_at)
             VALUES ('spk_0001', 'Person A', '[]', ?1)",
            [AT],
        )?;
        conn.execute(
            "INSERT INTO meeting_person_name_hidden (meeting_id, person_id, hidden_at)
             VALUES (?1, 'spk_0001', ?2)",
            rusqlite::params![MEETING, AT],
        )?;
        Ok(())
    })
    .expect("fixture");

    reprocess(&db, MEETING, AT, None).expect("reprocess");

    let rows = db
        .with_conn(|conn| NameVisibilityRepo::count(conn, "spk_0001"))
        .expect("visibility");
    assert_eq!(rows, 1, "reprocessing must keep the hiding decision");
}

#[test]
fn run_next_folds_short_clusters_before_registration() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio = audio_file(&directory);
    let db = setup_db(Some(&audio));
    set_min_speech_match(&db, 10_000);
    enqueue(&db, MEETING, AT).expect("enqueue");

    let mut custom = diarization();
    custom.clusters[0].speech_ms = 12_000;
    custom.clusters[1].speech_ms = 9_999;
    let executor = FakeExecutor::new().with_diarization(custom);

    let outcome = run_next(&db, &executor, AT, RetryPolicy::default()).expect("run");
    let output = match outcome {
        RunOutcome::Completed { output, .. } => output,
        other => panic!("unexpected outcome: {other:?}"),
    };
    let registration = output.registration.expect("registration");
    assert_eq!(
        registration.clusters, 2,
        "short cluster must not be a speaker"
    );

    let clusters = db
        .with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, MEETING))
        .expect("clusters");
    assert_eq!(clusters.len(), 2);
    let known = clusters
        .iter()
        .find(|cluster| cluster.local_label == "SPK_00")
        .expect("kept cluster");
    let unknown = clusters
        .iter()
        .find(|cluster| cluster.local_label == "SPK_UNKNOWN")
        .expect("unknown cluster");
    assert_eq!(known.speech_ms, 12_000);
    assert_eq!(unknown.speech_ms, 9_999);
    assert_eq!(
        unknown.turns,
        vec![TimeRange {
            start_ms: 1_000,
            end_ms: 2_000,
        }]
    );
    assert_eq!(unknown.samples, 1);
    assert!(unknown.person_id.is_none());
    assert!(unknown.profile_id.is_none());
    assert_eq!(unknown.status, crate::db::models::SpeakerStatus::Unknown);
    assert_eq!(
        known.speech_ms + unknown.speech_ms,
        12_000 + 9_999,
        "speech totals must be preserved"
    );

    let segments = db
        .with_conn(|conn| SegmentsRepo::list_by_meeting(conn, MEETING))
        .expect("segments");
    assert_eq!(segments.len(), 2);
    assert_eq!(segments[0].local_label, "SPK_00");
    assert_eq!(segments[0].text, "hello world");
    assert_eq!(segments[1].local_label, "SPK_UNKNOWN");
    assert_eq!(segments[1].text, "again");
}

#[test]
fn run_next_never_matches_aggregated_unknown() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio = audio_file(&directory);
    let db = setup_db(Some(&audio));
    set_min_speech_match(&db, 10_000);

    // Seed one person/profile so a non-unknown cluster would have candidates.
    db.with_conn(|conn| {
        MeetingsRepo::create(conn, &new_meeting_with_id("meeting_seed", None)).map(|_| ())
    })
    .expect("seed meeting");
    let mut seed = diarization();
    seed.duration_ms = 130_000;
    seed.turns = vec![Turn {
        start_ms: 0,
        end_ms: 130_000,
        local_label: "SPK_00".to_string(),
    }];
    seed.clusters = vec![speaker_cluster("SPK_00", 130_000, 0, 130_000, 0.9, 5)];
    seed.stats.segments = 1;
    seed.stats.clusters = 1;
    register_diarization(&db, "meeting_seed", &seed, AT).expect("seed registration");

    enqueue(&db, MEETING, AT).expect("enqueue");
    let mut custom = diarization();
    custom.clusters = vec![
        speaker_cluster("SPK_00", 12_000, 0, 1_000, 0.9, 1),
        speaker_cluster(UNKNOWN_LABEL, 1_000, 1_000, 2_000, 0.0, 1),
        speaker_cluster("SPK_01", 9_000, 2_000, 3_000, 0.9, 1),
        speaker_cluster("SPK_02", 9_000, 3_000, 4_000, 0.9, 1),
        speaker_cluster("SPK_03", 9_000, 4_000, 5_000, 0.9, 1),
        speaker_cluster("SPK_04", 9_000, 5_000, 6_000, 0.9, 1),
    ];
    // The short clusters are unrelated voices: with a centroid far from the
    // only main cluster they must fold into SPK_UNKNOWN instead of being
    // attached to it.
    for cluster in custom
        .clusters
        .iter_mut()
        .filter(|cluster| cluster.speech_ms < 10_000)
    {
        cluster.embedding = vec![0.0, 1.0];
    }
    custom.turns = vec![
        Turn {
            start_ms: 0,
            end_ms: 1_000,
            local_label: "SPK_00".to_string(),
        },
        Turn {
            start_ms: 1_000,
            end_ms: 2_000,
            local_label: UNKNOWN_LABEL.to_string(),
        },
        Turn {
            start_ms: 2_000,
            end_ms: 3_000,
            local_label: "SPK_01".to_string(),
        },
        Turn {
            start_ms: 3_000,
            end_ms: 4_000,
            local_label: "SPK_02".to_string(),
        },
        Turn {
            start_ms: 4_000,
            end_ms: 5_000,
            local_label: "SPK_03".to_string(),
        },
        Turn {
            start_ms: 5_000,
            end_ms: 6_000,
            local_label: "SPK_04".to_string(),
        },
    ];
    custom.stats.segments = 6;
    custom.stats.clusters = 6;
    let executor = FakeExecutor::new().with_diarization(custom);

    let outcome = run_next(&db, &executor, AT, RetryPolicy::default()).expect("run");
    let output = match outcome {
        RunOutcome::Completed { output, .. } => output,
        other => panic!("unexpected outcome: {other:?}"),
    };
    assert_eq!(output.registration.expect("registration").clusters, 2);

    let clusters = db
        .with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, MEETING))
        .expect("clusters");
    let labels: Vec<&str> = clusters
        .iter()
        .map(|cluster| cluster.local_label.as_str())
        .collect();
    assert_eq!(labels, vec!["SPK_00", UNKNOWN_LABEL]);

    let unknown = clusters
        .iter()
        .find(|cluster| cluster.local_label == UNKNOWN_LABEL)
        .expect("unknown cluster");
    assert_eq!(unknown.speech_ms, 1_000 + 4 * 9_000);
    assert_eq!(unknown.status, SpeakerStatus::Unknown);
    assert!(unknown.person_id.is_none());
    assert!(unknown.profile_id.is_none());
    assert!(
        unknown.candidates.is_empty(),
        "SPK_UNKNOWN must not keep match candidates"
    );

    let people = db
        .with_conn(|conn| PeopleRepo::list(conn, false))
        .expect("people");
    assert_eq!(people.len(), 1, "no person may be created for unknown");
    let profiles = db
        .with_conn(|conn| VoiceProfilesRepo::list_all(conn))
        .expect("profiles");
    assert_eq!(profiles.len(), 1, "no profile may be created for unknown");

    let transcript = build_export(&db, MEETING, AT).expect("export");
    let exported = transcript
        .speakers
        .iter()
        .find(|speaker| speaker.local_label == UNKNOWN_LABEL)
        .expect("unknown speaker in export");
    assert!(exported.id.is_none());
    assert!(exported.profile_id.is_none());
    assert!(exported.suggested_id.is_none());
    assert_eq!(exported.status, SpeakerStatus::Unknown);
}

#[test]
fn run_next_skips_registration_when_clusters_exist() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio = audio_file(&directory);
    let db = setup_db(Some(&audio));
    register_diarization(&db, MEETING, &diarization(), AT).expect("pre-register");
    enqueue(&db, MEETING, AT).expect("enqueue");

    let outcome = run_next(&db, &FakeExecutor::new(), AT, RetryPolicy::default()).expect("run");
    let output = match outcome {
        RunOutcome::Completed { output, .. } => output,
        other => panic!("unexpected outcome: {other:?}"),
    };
    assert_eq!(output.segments, 2);
    assert!(output.registration.is_none());

    let stored = meeting(&db);
    assert_eq!(
        stored.diarization_model.as_deref(),
        Some("synthetic-segmentation")
    );
    assert_eq!(stored.diarization_version.as_deref(), Some("1"));

    let clusters = db
        .with_conn(|conn| MeetingSpeakersRepo::list_by_meeting(conn, MEETING))
        .expect("clusters");
    assert_eq!(clusters.len(), 2, "retry must not duplicate clusters");
}

#[test]
fn run_next_retries_transcription_failure_then_succeeds() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio = audio_file(&directory);
    let db = setup_db(Some(&audio));
    enqueue(&db, MEETING, AT).expect("enqueue");
    let executor = FakeExecutor::failing_transcribe(1);
    let policy = RetryPolicy::default();

    let first = run_next(&db, &executor, AT, policy).expect("first run");
    match first {
        RunOutcome::Retried { job } => {
            assert_eq!(job.status, JobStatus::Failed);
            assert_eq!(job.attempts, 1);
            assert_eq!(job.next_retry_at.as_deref(), Some(LATER));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(meeting(&db).status, MeetingStatus::Processing);
    assert!(
        run_next(&db, &executor, AT, policy)
            .expect("early run")
            .eq(&RunOutcome::Idle)
    );

    let second = run_next(&db, &executor, LATER, policy).expect("second run");
    assert!(matches!(second, RunOutcome::Completed { .. }));
    assert_eq!(executor.transcribe_calls.get(), 2);
    assert_eq!(meeting(&db).status, MeetingStatus::Ready);
}

#[test]
fn run_next_retries_diarization_failure() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio = audio_file(&directory);
    let db = setup_db(Some(&audio));
    enqueue(&db, MEETING, AT).expect("enqueue");
    let executor = FakeExecutor::failing_diarize(1);
    let policy = RetryPolicy::default();

    let first = run_next(&db, &executor, AT, policy).expect("first run");
    assert!(matches!(first, RunOutcome::Retried { .. }));
    assert_eq!(executor.diarize_calls.get(), 1);
    assert_eq!(meeting(&db).status, MeetingStatus::Processing);

    let second = run_next(&db, &executor, LATER, policy).expect("second run");
    assert!(matches!(second, RunOutcome::Completed { .. }));
    assert_eq!(executor.diarize_calls.get(), 2);
}

#[test]
fn run_next_exhausts_the_attempt_budget() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio = audio_file(&directory);
    let db = setup_db(Some(&audio));
    enqueue(&db, MEETING, AT).expect("enqueue");
    let executor = FakeExecutor::failing_transcribe(3);
    let policy = RetryPolicy::default();

    let first = run_next(&db, &executor, AT, policy).expect("first");
    assert!(matches!(first, RunOutcome::Retried { .. }));
    let second = run_next(&db, &executor, LATER, policy).expect("second");
    let third_at = match second {
        RunOutcome::Retried { job } => job.next_retry_at.expect("retry at"),
        other => panic!("unexpected outcome: {other:?}"),
    };
    let third = run_next(&db, &executor, &third_at, policy).expect("third");
    match third {
        RunOutcome::Failed { job } => {
            assert_eq!(job.attempts, DEFAULT_MAX_ATTEMPTS);
            assert!(job.next_retry_at.is_none());
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(meeting(&db).status, MeetingStatus::Failed);
}

#[test]
fn run_next_cancellation_between_stages_stops_before_persisting() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio = audio_file(&directory);
    let db = setup_db(Some(&audio));
    enqueue(&db, MEETING, AT).expect("enqueue");
    let job = claim_next(&db, AT, RetryPolicy::default())
        .expect("claim")
        .expect("job");

    let executor = CancellingExecutor {
        db: &db,
        job_id: job.id,
        transcription: transcription(),
        diarization: diarization(),
    };
    let error = super::pipeline::execute(&db, &executor, &job, AT).expect_err("must be cancelled");
    assert!(matches!(
        error,
        PipelineError::Queue(QueueError::JobCancelled(_))
    ));

    let stored = only_job(&db);
    assert_eq!(stored.status, JobStatus::Cancelled);
    assert_eq!(meeting(&db).status, MeetingStatus::Imported);
    let segments = db
        .with_conn(|conn| SegmentsRepo::list_by_meeting(conn, MEETING))
        .expect("segments");
    assert!(segments.is_empty());
}

#[test]
fn missing_audio_fails_job_without_leaking_a_path() {
    let db = setup_db(None);
    enqueue(&db, MEETING, AT).expect("enqueue");
    let policy = RetryPolicy {
        max_attempts: 1,
        ..RetryPolicy::default()
    };

    let outcome = run_next(&db, &FakeExecutor::new(), AT, policy).expect("run");
    assert!(matches!(outcome, RunOutcome::Failed { .. }));
    let job = only_job(&db);
    let error = job.error.expect("error");
    assert!(error.contains("no normalized audio"));
    assert!(!error.contains('/'));
    assert_eq!(meeting(&db).status, MeetingStatus::Failed);
}

#[test]
fn missing_audio_file_fails_job() {
    let db = setup_db(Some("synthetic/missing/audio.wav"));
    enqueue(&db, MEETING, AT).expect("enqueue");
    let policy = RetryPolicy {
        max_attempts: 1,
        ..RetryPolicy::default()
    };

    let outcome = run_next(&db, &FakeExecutor::new(), AT, policy).expect("run");
    assert!(matches!(outcome, RunOutcome::Failed { .. }));
    let job = only_job(&db);
    let error = job.error.expect("error");
    assert!(error.contains("audio file is missing"));
    assert!(!error.contains("synthetic"));
}

#[test]
fn registered_turns_ignore_superseded_clusters() {
    use crate::db::meeting_speakers::NewMeetingSpeaker;

    let db = setup_db(None);
    db.with_conn(|conn| {
        let live = MeetingSpeakersRepo::create(
            conn,
            &NewMeetingSpeaker {
                meeting_id: MEETING.to_string(),
                local_label: "SPK_00".to_string(),
                turns: vec![TimeRange {
                    start_ms: 0,
                    end_ms: 1_000,
                }],
                speech_ms: 1_000,
                samples: 1,
                embedding: vec![1.0, 0.0],
                model: "synthetic".to_string(),
                model_version: "1".to_string(),
                quality: 0.9,
                created_at: AT.to_string(),
                exclusive_turns: Vec::new(),
                active_turns: Vec::new(),
            },
        )?;
        let retired = MeetingSpeakersRepo::create(
            conn,
            &NewMeetingSpeaker {
                meeting_id: MEETING.to_string(),
                local_label: "SPK_01".to_string(),
                turns: vec![TimeRange {
                    start_ms: 1_000,
                    end_ms: 2_000,
                }],
                speech_ms: 1_000,
                samples: 1,
                embedding: vec![0.0, 1.0],
                model: "synthetic".to_string(),
                model_version: "1".to_string(),
                quality: 0.9,
                created_at: AT.to_string(),
                exclusive_turns: Vec::new(),
                active_turns: Vec::new(),
            },
        )?;
        MeetingSpeakersRepo::supersede_in(conn, &retired.id, std::slice::from_ref(&live.id), AT)?;
        Ok(())
    })
    .expect("fixture");

    let turns = super::pipeline::registered_turns(&db, MEETING).expect("turns");
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].local_label, "SPK_00");
}

#[test]
fn reprocess_stores_the_retention_deadline_from_the_caller() {
    let directory = tempfile::tempdir().expect("tempdir");
    let audio = audio_file(&directory);
    let db = setup_db(Some(&audio));
    let deadline = "2030-01-01T00:00:00Z";

    let first = reprocess(&db, MEETING, AT, Some(deadline)).expect("reprocess with deadline");
    assert_eq!(
        meeting(&db).audio_delete_after.as_deref(),
        Some(deadline),
        "days mode passes a fresh deadline"
    );
    cancel(&db, first.id, AT).expect("cancel pending job");

    reprocess(&db, MEETING, AT, None).expect("reprocess without deadline");
    assert!(
        meeting(&db).audio_delete_after.is_none(),
        "keep/after_processing clear the deadline"
    );
}
