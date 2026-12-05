//! Single background worker that drains the persistent job queue.
//!
//! The worker runs on its own OS thread and calls the synchronous
//! `queue::run_next`. It is created once in Tauri `setup` after all managed
//! state exists. `Condvar` avoids a busy loop: after `Idle` the thread waits up
//! to one second for a notification or for a retry deadline.

#[cfg(test)]
mod tests;

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::asr::AsrClient;
use crate::db::Database;
use crate::diarize::Diarizer;
use crate::queue::{
    LocalPipeline, PipelineExecutor, QueueResult, RetryPolicy, RunOutcome, run_next,
};

/// Handle to the single application worker thread.
pub struct Worker {
    wake: Arc<(Mutex<bool>, Condvar)>,
}

impl Worker {
    /// Start the worker thread. Call after `app.manage` for database, audio,
    /// ASR, and diarizer state.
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

fn run_loop(app: AppHandle, wake: Arc<(Mutex<bool>, Condvar)>) {
    let policy = RetryPolicy::default();
    loop {
        let Some(db) = app.try_state::<Database>() else {
            wait_for_work(&wake, Duration::from_secs(1));
            continue;
        };
        let asr = app.state::<Option<AsrClient>>();
        let diarizer = app.state::<Option<Diarizer>>();
        let pipeline = LocalPipeline::new(asr.as_ref(), diarizer.as_ref());

        let now = crate::queue::now_rfc3339();
        match run_iteration(&db, &pipeline, &now, policy) {
            Ok(RunOutcome::Idle) => wait_for_work(&wake, Duration::from_secs(1)),
            Ok(_) => {}
            Err(_) => wait_for_work(&wake, Duration::from_secs(5)),
        }
    }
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
