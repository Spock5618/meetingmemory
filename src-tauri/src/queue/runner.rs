//! One job-run orchestration: claim, execute, complete or fail.

use crate::db::Database;
use crate::db::models::Job;

use super::RetryPolicy;
use super::error::{PipelineError, QueueError, QueueResult};
use super::lifecycle::{FailureOutcome, claim_next, complete, fail};
use super::pipeline::{PipelineExecutor, PipelineOutput, execute};

/// Outcome of one `run_next` call.
#[derive(Debug, Clone, PartialEq)]
pub enum RunOutcome {
    /// No job was ready.
    Idle,
    Completed {
        job: Job,
        output: PipelineOutput,
    },
    Retried {
        job: Job,
    },
    Failed {
        job: Job,
    },
    /// The job was cancelled while it was running; the row is unchanged.
    Cancelled {
        job_id: i64,
    },
}

/// Claim and execute at most one ready job.
///
/// The function is synchronous and may run a blocking diarization pass. Call it
/// from a dedicated worker thread, not directly on the Tauri UI thread.
pub fn run_next(
    db: &Database,
    executor: &impl PipelineExecutor,
    now: &str,
    policy: RetryPolicy,
) -> QueueResult<RunOutcome> {
    let Some(job) = claim_next(db, now, policy)? else {
        return Ok(RunOutcome::Idle);
    };

    match execute(db, executor, &job, now) {
        Ok(output) => match complete(db, job.id, now) {
            Ok(job) => Ok(RunOutcome::Completed { job, output }),
            Err(QueueError::JobCancelled(_)) | Err(QueueError::JobNotRunning { .. }) => {
                Ok(RunOutcome::Cancelled { job_id: job.id })
            }
            Err(error) => Err(error),
        },
        Err(PipelineError::Queue(QueueError::JobCancelled(_)))
        | Err(PipelineError::Queue(QueueError::JobNotRunning { .. })) => {
            Ok(RunOutcome::Cancelled { job_id: job.id })
        }
        Err(error) => {
            let message = error
                .stable_code()
                .map(str::to_string)
                .unwrap_or_else(|| error.to_string());
            match fail(db, job.id, &message, now, policy) {
                Ok(FailureOutcome::Retry { job, .. }) => Ok(RunOutcome::Retried { job }),
                Ok(FailureOutcome::Exhausted { job }) => Ok(RunOutcome::Failed { job }),
                Err(QueueError::JobCancelled(_)) | Err(QueueError::JobNotRunning { .. }) => {
                    Ok(RunOutcome::Cancelled { job_id: job.id })
                }
                Err(error) => Err(error),
            }
        }
    }
}
