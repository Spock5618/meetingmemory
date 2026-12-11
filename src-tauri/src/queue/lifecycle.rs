//! Queue lifecycle: enqueue, claim, progress, completion, retries, cancel and
//! restart recovery.
//!
//! Every state transition that touches both a job and its meeting runs in one
//! SQLite transaction. A retry reuses the same job row: `attempts` counts
//! started runs, and `next_retry_at` makes the job visible to the claim query
//! again when its backoff deadline passes.

use rusqlite::Connection;

use crate::db::Database;
use crate::db::jobs::{JobUpdate, JobsRepo, NewJob};
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::MeetingsRepo;
use crate::db::models::{Job, JobStatus, MeetingStatus};
use crate::db::segments::SegmentsRepo;

use super::error::{QueueError, QueueResult};
use super::time::{add_ms, parse_rfc3339_ms};
use super::{JOB_TYPE_PIPELINE, PipelineStage, RetryPolicy};

/// Result of a failed pipeline run.
#[derive(Debug, Clone, PartialEq)]
pub enum FailureOutcome {
    /// The job is scheduled for another attempt.
    Retry { job: Job, next_retry_at: String },
    /// The attempt budget is exhausted; the meeting is failed.
    Exhausted { job: Job },
}

/// Create a pending pipeline job for an imported or failed meeting.
pub fn enqueue(db: &Database, meeting_id: &str, now: &str) -> QueueResult<Job> {
    validate_now(now)?;
    db.with_conn(|conn| Ok(enqueue_in(conn, meeting_id, now)))?
}

/// Reset a meeting's pipeline state and queue a fresh run.
///
/// Old segments, clusters (including superseded rows) and jobs are removed in
/// the same transaction as the new job. People and voice profiles are left
/// untouched; the caller checks that the normalized audio still exists and
/// passes the retention deadline computed for the current mode.
pub fn reprocess(
    db: &Database,
    meeting_id: &str,
    now: &str,
    audio_delete_after: Option<&str>,
) -> QueueResult<Job> {
    validate_now(now)?;
    db.with_conn(|conn| Ok(reprocess_in(conn, meeting_id, now, audio_delete_after)))?
}

/// Take the next pending or retry-ready job and mark it running.
pub fn claim_next(db: &Database, now: &str, policy: RetryPolicy) -> QueueResult<Option<Job>> {
    validate_now(now)?;
    policy.validate()?;
    db.with_conn(|conn| Ok(claim_in(conn, now)))?
}

/// Record the start of a pipeline stage. This is also the cooperative
/// cancellation checkpoint between long stages.
pub fn stage(db: &Database, job_id: i64, stage: PipelineStage, now: &str) -> QueueResult<Job> {
    validate_now(now)?;
    db.with_conn(|conn| Ok(stage_in(conn, job_id, stage, now)))?
}

/// Mark a running job as done and the meeting as ready.
pub fn complete(db: &Database, job_id: i64, now: &str) -> QueueResult<Job> {
    validate_now(now)?;
    db.with_conn(|conn| Ok(complete_in(conn, job_id, now)))?
}

/// Record a failed run, scheduling a retry while attempts remain.
pub fn fail(
    db: &Database,
    job_id: i64,
    error: &str,
    now: &str,
    policy: RetryPolicy,
) -> QueueResult<FailureOutcome> {
    validate_now(now)?;
    policy.validate()?;
    db.with_conn(|conn| Ok(fail_in(conn, job_id, error, now, policy)))?
}

/// Cancel a pending, running, or retry-waiting job.
pub fn cancel(db: &Database, job_id: i64, now: &str) -> QueueResult<Job> {
    validate_now(now)?;
    db.with_conn(|conn| Ok(cancel_in(conn, job_id, now)))?
}

/// Requeue jobs left running by a crash or a previous process.
///
/// Interrupted runs keep their consumed attempt. When the attempt budget is
/// already exhausted the job and meeting become failed instead of retrying
/// forever.
pub fn recover_interrupted(db: &Database, now: &str, policy: RetryPolicy) -> QueueResult<usize> {
    validate_now(now)?;
    policy.validate()?;
    db.with_conn(|conn| Ok(recover_in(conn, now, policy)))?
}

fn validate_now(now: &str) -> QueueResult<()> {
    if parse_rfc3339_ms(now).is_none() {
        return Err(QueueError::InvalidTimestamp);
    }
    Ok(())
}

fn enqueue_in(conn: &Connection, meeting_id: &str, now: &str) -> QueueResult<Job> {
    let meeting = MeetingsRepo::get(conn, meeting_id)?
        .ok_or_else(|| QueueError::MeetingNotFound(meeting_id.to_string()))?;
    if !matches!(
        meeting.status,
        MeetingStatus::Imported | MeetingStatus::Failed
    ) {
        return Err(QueueError::MeetingNotEnqueueable(meeting.status.as_str()));
    }
    if JobsRepo::active_for_meeting(conn, meeting_id)?.is_some() {
        return Err(QueueError::JobAlreadyActive(meeting_id.to_string()));
    }

    Ok(JobsRepo::create(
        conn,
        &NewJob {
            meeting_id: Some(meeting_id.to_string()),
            job_type: JOB_TYPE_PIPELINE.to_string(),
            status: JobStatus::Pending,
            progress: 0.0,
            error: None,
            attempts: 0,
            next_retry_at: None,
            created_at: now.to_string(),
        },
    )?)
}

fn reprocess_in(
    conn: &mut Connection,
    meeting_id: &str,
    now: &str,
    audio_delete_after: Option<&str>,
) -> QueueResult<Job> {
    let tx = conn.transaction()?;
    if MeetingsRepo::get(&tx, meeting_id)?.is_none() {
        return Err(QueueError::MeetingNotFound(meeting_id.to_string()));
    }
    if JobsRepo::active_for_meeting(&tx, meeting_id)?.is_some() {
        return Err(QueueError::JobAlreadyActive(meeting_id.to_string()));
    }

    SegmentsRepo::delete_by_meeting(&tx, meeting_id)?;
    MeetingSpeakersRepo::delete_by_meeting(&tx, meeting_id)?;
    JobsRepo::delete_by_meeting(&tx, meeting_id)?;
    MeetingsRepo::update_status(&tx, meeting_id, MeetingStatus::Imported)?;
    MeetingsRepo::update_audio_delete_after(&tx, meeting_id, audio_delete_after)?;

    let job = JobsRepo::create(
        &tx,
        &NewJob {
            meeting_id: Some(meeting_id.to_string()),
            job_type: JOB_TYPE_PIPELINE.to_string(),
            status: JobStatus::Pending,
            progress: 0.0,
            error: None,
            attempts: 0,
            next_retry_at: None,
            created_at: now.to_string(),
        },
    )?;
    tx.commit()?;
    Ok(job)
}

fn claim_in(conn: &Connection, now: &str) -> QueueResult<Option<Job>> {
    let Some(job) = JobsRepo::claim_ready(conn, now)? else {
        return Ok(None);
    };
    if let Some(meeting_id) = job.meeting_id.as_deref() {
        MeetingsRepo::update_status(conn, meeting_id, MeetingStatus::Processing)?;
    }
    Ok(Some(job))
}

fn stage_in(conn: &Connection, job_id: i64, stage: PipelineStage, now: &str) -> QueueResult<Job> {
    let job = require_job(conn, job_id)?;
    require_running(&job)?;

    let progress = stage.progress();
    if progress + f64::EPSILON < job.progress {
        return Err(QueueError::ProgressRegression);
    }

    Ok(JobsRepo::update(
        conn,
        job_id,
        &JobUpdate {
            status: JobStatus::Running,
            progress: job.progress.max(progress),
            error: None,
            attempts: job.attempts,
            next_retry_at: None,
            updated_at: now.to_string(),
        },
    )?)
}

fn complete_in(conn: &mut Connection, job_id: i64, now: &str) -> QueueResult<Job> {
    let tx = conn.transaction()?;
    let job = require_job(&tx, job_id)?;
    require_running(&job)?;

    let job = JobsRepo::update(
        &tx,
        job_id,
        &JobUpdate {
            status: JobStatus::Done,
            progress: 1.0,
            error: None,
            attempts: job.attempts,
            next_retry_at: None,
            updated_at: now.to_string(),
        },
    )?;
    if let Some(meeting_id) = job.meeting_id.as_deref() {
        MeetingsRepo::update_status(&tx, meeting_id, MeetingStatus::Ready)?;
    }
    tx.commit()?;
    Ok(job)
}

fn fail_in(
    conn: &mut Connection,
    job_id: i64,
    error: &str,
    now: &str,
    policy: RetryPolicy,
) -> QueueResult<FailureOutcome> {
    let tx = conn.transaction()?;
    let job = require_job(&tx, job_id)?;
    require_running(&job)?;

    let will_retry = job.attempts < policy.max_attempts;
    let next_retry_at = if will_retry {
        Some(add_ms(now, policy.delay_ms(job.attempts)).ok_or(QueueError::InvalidTimestamp)?)
    } else {
        None
    };
    let job = JobsRepo::update(
        &tx,
        job_id,
        &JobUpdate {
            status: JobStatus::Failed,
            progress: job.progress,
            error: Some(sanitize_failure(error)),
            attempts: job.attempts,
            next_retry_at: next_retry_at.clone(),
            updated_at: now.to_string(),
        },
    )?;
    if let Some(meeting_id) = job.meeting_id.as_deref() {
        let meeting_status = if will_retry {
            MeetingStatus::Processing
        } else {
            MeetingStatus::Failed
        };
        MeetingsRepo::update_status(&tx, meeting_id, meeting_status)?;
    }
    tx.commit()?;

    Ok(if let Some(next_retry_at) = next_retry_at {
        FailureOutcome::Retry { job, next_retry_at }
    } else {
        FailureOutcome::Exhausted { job }
    })
}

fn cancel_in(conn: &mut Connection, job_id: i64, now: &str) -> QueueResult<Job> {
    let tx = conn.transaction()?;
    let job = require_job(&tx, job_id)?;
    let cancellable = matches!(job.status, JobStatus::Pending | JobStatus::Running)
        || (job.status == JobStatus::Failed && job.next_retry_at.is_some());
    if !cancellable {
        return Err(QueueError::JobNotCancellable {
            id: job_id,
            status: job.status.as_str(),
        });
    }

    let job = JobsRepo::update(
        &tx,
        job_id,
        &JobUpdate {
            status: JobStatus::Cancelled,
            progress: job.progress,
            error: job.error.clone(),
            attempts: job.attempts,
            next_retry_at: None,
            updated_at: now.to_string(),
        },
    )?;
    if let Some(meeting_id) = job.meeting_id.as_deref()
        && let Some(meeting) = MeetingsRepo::get(&tx, meeting_id)?
        && meeting.status == MeetingStatus::Processing
    {
        MeetingsRepo::update_status(&tx, meeting_id, MeetingStatus::Imported)?;
    }
    tx.commit()?;
    Ok(job)
}

fn recover_in(conn: &mut Connection, now: &str, policy: RetryPolicy) -> QueueResult<usize> {
    let tx = conn.transaction()?;
    let running = JobsRepo::list_by_status(&tx, JobStatus::Running)?;
    let count = running.len();
    for job in running {
        let will_retry = job.attempts < policy.max_attempts;
        let next_retry_at = if will_retry {
            Some(now.to_string())
        } else {
            None
        };
        let job = JobsRepo::update(
            &tx,
            job.id,
            &JobUpdate {
                status: JobStatus::Failed,
                progress: job.progress,
                error: Some("interrupted by restart".to_string()),
                attempts: job.attempts,
                next_retry_at,
                updated_at: now.to_string(),
            },
        )?;
        if let Some(meeting_id) = job.meeting_id.as_deref() {
            let meeting_status = if will_retry {
                MeetingStatus::Processing
            } else {
                MeetingStatus::Failed
            };
            MeetingsRepo::update_status(&tx, meeting_id, meeting_status)?;
        }
    }
    tx.commit()?;
    Ok(count)
}

fn require_job(conn: &Connection, job_id: i64) -> QueueResult<Job> {
    JobsRepo::get(conn, job_id)?.ok_or(QueueError::JobNotFound(job_id))
}

fn require_running(job: &Job) -> QueueResult<()> {
    match job.status {
        JobStatus::Running => Ok(()),
        JobStatus::Cancelled => Err(QueueError::JobCancelled(job.id)),
        status => Err(QueueError::JobNotRunning {
            id: job.id,
            status: status.as_str(),
        }),
    }
}

/// Keep the persisted failure reason bounded and single-line. The underlying
/// errors are already sanitized by their modules; this is a final guard against
/// oversized or control-character-heavy messages.
fn sanitize_failure(error: &str) -> String {
    let cleaned: String = error
        .chars()
        .filter(|character| !character.is_control())
        .take(500)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "pipeline failed".to_string()
    } else {
        trimmed.to_string()
    }
}
