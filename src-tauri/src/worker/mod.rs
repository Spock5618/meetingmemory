//! Single background worker that drains the persistent job queue.
//!
//! The worker runs on its own OS thread and calls the synchronous
//! `queue::run_next`. It is created once in Tauri `setup` after all managed
//! state exists. `Condvar` avoids a busy loop: after `Idle` the thread waits up
//! to one second for a notification or for a retry deadline.
//!
//! While idle it also runs retention cleanup every six hours. The schedule uses
//! a monotonic `Instant`; only the cleanup timestamp comes from the clock.

#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use crate::audio::AudioImporter;
use crate::db::Database;
use crate::queue::{
    LocalPipeline, PipelineExecutor, QueueResult, RetryPolicy, RunOutcome, run_next,
};
use crate::retention;
use crate::runtime::Runtime;

/// Interval between periodic retention cleanup runs.
pub const RETENTION_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// Handle to the single application worker thread.
pub struct Worker {
    wake: Arc<(Mutex<bool>, Condvar)>,
}

impl Worker {
    /// Start the worker thread. Call after `app.manage` for database, audio,
    /// runtime, and the other managed state.
    pub fn spawn(app: AppHandle) -> std::io::Result<Self> {
        let wake = Arc::new((Mutex::new(false), Condvar::new()));
        let thread_wake = Arc::clone(&wake);
        std::thread::Builder::new()
            .name("meetingmemory-worker".to_string())
            .spawn(move || run_loop(app, thread_wake))?;
        Ok(Self { wake })
    }

    /// Wake the loop after enqueue or cancellation.
    pub fn notify(&self) {
        let (lock, cvar) = &*self.wake;
        if let Ok(mut pending) = lock.lock() {
            *pending = true;
            cvar.notify_one();
        }
    }
}

/// One loop iteration, separated from Tauri so it can be tested directly.
pub fn run_iteration(
    db: &Database,
    executor: &impl PipelineExecutor,
    now: &str,
    policy: RetryPolicy,
) -> QueueResult<RunOutcome> {
    run_next(db, executor, now, policy)
}

/// Monotonic retention schedule. Tests can inject `now` instead of waiting.
pub(crate) struct RetentionSchedule {
    interval: Duration,
    next_due: Instant,
}

impl RetentionSchedule {
    pub(crate) fn new(interval: Duration) -> Self {
        Self {
            interval,
            next_due: Instant::now() + interval,
        }
    }

    /// Return `true` at most once per interval and advance the deadline.
    pub(crate) fn take_due(&mut self, now: Instant) -> bool {
        if now < self.next_due {
            return false;
        }
        self.next_due = now + self.interval;
        true
    }
}

fn run_loop(app: AppHandle, wake: Arc<(Mutex<bool>, Condvar)>) {
    let policy = RetryPolicy::default();
    let mut schedule = RetentionSchedule::new(RETENTION_INTERVAL);
    loop {
        let Some(db) = app.try_state::<Database>() else {
            wait_for_work(&wake, Duration::from_secs(1));
            continue;
        };
        let Some(runtime) = app.try_state::<Runtime>() else {
            wait_for_work(&wake, Duration::from_secs(1));
            continue;
        };
        let snapshot = runtime.snapshot();
        let mut pipeline =
            LocalPipeline::new(snapshot.asr.as_deref(), snapshot.diarizer.as_deref());
        if let Some(paths) = app.try_state::<crate::AppPaths>() {
            pipeline = pipeline.with_voices_dir(paths.app_data.clone());
        }

        let now = crate::queue::now_rfc3339();
        let outcome = runtime.with_pipeline(|| run_iteration(&db, &pipeline, &now, policy));
        match outcome {
            Ok(RunOutcome::Idle) => {
                wait_for_work(&wake, Duration::from_secs(1));
                run_housekeeping(&app, &db, &mut schedule);
            }
            Ok(outcome) => {
                if let Some(audio) = app.try_state::<AudioImporter>() {
                    after_success(&db, &audio.audio_dir(), &outcome);
                }
                if let Some(failure) =
                    auto_export_after_success(&db, &outcome, &crate::queue::now_rfc3339())
                {
                    let _ = app.emit(crate::export::AUTO_EXPORT_FAILED_EVENT, &failure);
                }
            }
            Err(_) => wait_for_work(&wake, Duration::from_secs(5)),
        }
    }
}

fn run_housekeeping(app: &AppHandle, db: &Database, schedule: &mut RetentionSchedule) {
    if !schedule.take_due(Instant::now()) {
        return;
    }
    let Some(audio) = app.try_state::<AudioImporter>() else {
        return;
    };
    let now = crate::queue::now_rfc3339();
    if let Err(error) = retention::cleanup(db, &audio.audio_dir(), &now) {
        // Keep diagnostics to a stable error without paths or file names.
        eprintln!("periodic retention cleanup skipped: {error}");
    }
}

/// Apply the `after_processing` policy only for a truly completed job.
///
/// A retry, failure, or cancellation leaves the audio untouched. The mode is
/// read inside `remove_audio_after_success` at completion time; a deletion
/// error is logged and never changes the job status.
fn after_success(db: &Database, audio_dir: &Path, outcome: &RunOutcome) {
    let RunOutcome::Completed { job, .. } = outcome else {
        return;
    };
    let Some(meeting_id) = job.meeting_id.as_deref() else {
        return;
    };
    if let Err(error) = retention::remove_audio_after_success(db, audio_dir, meeting_id) {
        // Stable code only: no paths, meeting IDs, or file names.
        eprintln!("retention after processing skipped: {error}");
    }
}

/// Auto-export a completed meeting when the feature is enabled. Errors are
/// logged as a stable code and returned for a UI event; the job stays done.
fn auto_export_after_success(
    db: &Database,
    outcome: &RunOutcome,
    now: &str,
) -> Option<crate::export::AutoExportFailure> {
    let RunOutcome::Completed { job, .. } = outcome else {
        return None;
    };
    let meeting_id = job.meeting_id.as_deref()?;
    let failure = crate::export::auto_export_failure_after_ready(db, meeting_id, now)?;
    eprintln!("auto export after processing failed: {}", failure.code);
    Some(failure)
}

fn wait_for_work(wake: &(Mutex<bool>, Condvar), timeout: Duration) {
    let (lock, cvar) = wake;
    let guard = match lock.lock() {
        Ok(guard) => guard,
        Err(_) => {
            std::thread::sleep(timeout);
            return;
        }
    };
    let (mut guard, _) = match cvar.wait_timeout_while(guard, timeout, |pending| !*pending) {
        Ok(result) => result,
        Err(_) => return,
    };
    *guard = false;
}
