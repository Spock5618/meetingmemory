//! Local audio retention policy and cleanup.
//!
//! The authoritative deadline is `meetings.audio_delete_after`; the presence of
//! audio is `meetings.audio_path IS NOT NULL`. Retention removes only the
//! normalized WAV under the app-data `audio/` directory and clears
//! `audio_path` afterwards. Transcripts, segments, embeddings, profiles,
//! people, jobs, and history are never touched.

mod apply;
mod deadline;
mod error;
mod files;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::Path;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::db::meetings::MeetingsRepo;
use crate::db::settings::SettingsRepo;
use crate::db::{Database, DbError, DbResult};
use crate::queue::time::parse_rfc3339_ms;

pub use apply::{RetentionApplyReport, RetentionPreview, apply_to_existing, preview};
pub use deadline::deadline_for;
pub use error::{RetentionError, RetentionResult};
pub use files::{Removal, remove_audio_file};

use files::cleanup_audio_dir;

/// Historical default used to read installs that stored only a day count.
pub const DEFAULT_AUDIO_RETENTION_DAYS: u32 = 7;
/// Upper bound accepted from settings.
pub const MAX_AUDIO_RETENTION_DAYS: u32 = 3650;
/// Leftover `.wav.part` files younger than this are left to an active import.
pub const PARTIAL_MAX_AGE_MS: i64 = 24 * 60 * 60 * 1_000;

/// How long normalized audio is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetentionMode {
    /// Never delete audio automatically (the safe default).
    #[default]
    Keep,
    /// Delete the full audio after a successful processing run.
    AfterProcessing,
    /// Delete audio after a fixed number of days.
    Days,
}

impl RetentionMode {
    /// Stable value stored in `settings.audio_retention_mode`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::AfterProcessing => "after_processing",
            Self::Days => "days",
        }
    }

    /// Parse a stored value; unknown or malformed modes mean `Keep`.
    pub fn parse(value: &str) -> Self {
        match value {
            "after_processing" => Self::AfterProcessing,
            "days" => Self::Days,
            _ => Self::Keep,
        }
    }
}

/// Audio retention settings read from the `settings` table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionSettings {
    pub mode: RetentionMode,
    pub audio_retention_days: u32,
}

impl Default for RetentionSettings {
    fn default() -> Self {
        Self {
            mode: RetentionMode::Keep,
            audio_retention_days: DEFAULT_AUDIO_RETENTION_DAYS,
        }
    }
}

impl RetentionSettings {
    /// Read the mode and days, preserving legacy installs.
    ///
    /// A missing mode key plus a positive day count is read as `days`; a
    /// missing days key or `0` is read as `keep`. In `days` mode a missing day
    /// count falls back to the historical seven days. Malformed day JSON in
    /// `days` mode is an error; in other modes the value is only a UI
    /// placeholder and may be ignored.
    pub fn load(conn: &Connection) -> DbResult<Self> {
        let mode_key = SettingsRepo::retention_mode(conn)?;
        let mode = match mode_key.as_deref() {
            Some(value) => RetentionMode::parse(value),
            None => match SettingsRepo::audio_retention_days(conn)? {
                Some(days) if days > 0 => RetentionMode::Days,
                _ => RetentionMode::Keep,
            },
        };
        let stored_days = match mode {
            RetentionMode::Days => SettingsRepo::audio_retention_days(conn)?,
            RetentionMode::Keep | RetentionMode::AfterProcessing => {
                // The day count is only a hidden UI placeholder here. A broken
                // JSON value is ignored, but a real database failure is not.
                match SettingsRepo::audio_retention_days(conn) {
                    Ok(days) => days,
                    Err(DbError::InvalidData(_)) | Err(DbError::Json(_)) => None,
                    Err(error) => return Err(error),
                }
            }
        };
        Ok(Self {
            mode,
            audio_retention_days: stored_days.unwrap_or(DEFAULT_AUDIO_RETENTION_DAYS),
        })
    }

    pub fn validate(self) -> RetentionResult<()> {
        if self.mode == RetentionMode::Days
            && !(1..=MAX_AUDIO_RETENTION_DAYS).contains(&self.audio_retention_days)
        {
            return Err(RetentionError::InvalidRetentionDays(
                self.audio_retention_days,
            ));
        }
        Ok(())
    }
}

/// Summary of one cleanup run.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CleanupReport {
    pub due: usize,
    pub deleted: usize,
    pub missing: usize,
    pub skipped: usize,
    pub failed: usize,
    pub orphans_removed: usize,
    pub partials_removed: usize,
}

/// Remove expired normalized audio and clean up orphaned files.
///
/// `now` is canonical UTC (`YYYY-MM-DDTHH:MM:SSZ`). Top-level errors are only
/// database, settings, or invalid-timestamp failures; per-file failures are
/// counted in the report and do not stop the remaining work.
pub fn cleanup(db: &Database, audio_dir: &Path, now: &str) -> RetentionResult<CleanupReport> {
    let now_ms = parse_rfc3339_ms(now).ok_or(RetentionError::InvalidTimestamp)?;
    let settings = db.with_conn(|conn| RetentionSettings::load(conn))?;
    settings.validate()?;

    let mut report = CleanupReport::default();
    if settings.mode == RetentionMode::Days {
        let candidates =
            db.with_conn(|conn| MeetingsRepo::list_audio_cleanup_candidates(conn, now))?;
        report.due = candidates.len();
        for candidate in candidates {
            let Some(deadline_ms) = parse_rfc3339_ms(&candidate.audio_delete_after) else {
                report.skipped += 1;
                continue;
            };
            if deadline_ms > now_ms {
                report.skipped += 1;
                continue;
            }

            match remove_audio_file(audio_dir, &candidate.id) {
                Ok(Removal::Deleted) => {
                    match db.with_conn(|conn| MeetingsRepo::clear_audio_path(conn, &candidate.id)) {
                        Ok(()) => report.deleted += 1,
                        Err(_) => report.failed += 1,
                    }
                }
                Ok(Removal::Missing) => {
                    match db.with_conn(|conn| MeetingsRepo::clear_audio_path(conn, &candidate.id)) {
                        Ok(()) => report.missing += 1,
                        Err(_) => report.failed += 1,
                    }
                }
                Ok(Removal::Skipped) => report.skipped += 1,
                Err(_) => report.failed += 1,
            }
        }
    }

    let references = db.with_conn(|conn| MeetingsRepo::list_audio_references(conn))?;
    let referenced: HashMap<String, bool> = references
        .into_iter()
        .map(|(id, audio_path)| (id, audio_path.is_some()))
        .collect();
    let scan = cleanup_audio_dir(audio_dir, &referenced, now_ms);
    report.orphans_removed = scan.orphans_removed;
    report.partials_removed = scan.partials_removed;
    report.failed += scan.failed;

    Ok(report)
}

/// Persist the mode and day count in one transaction.
///
/// Entering `keep` or `after_processing` clears every existing deadline so a
/// stale date cannot fire after the user returns to `days`. Saving `days`
/// never recalculates existing deadlines; that stays an explicit
/// preview/apply action.
pub fn save(db: &Database, mode: RetentionMode, days: u32) -> RetentionResult<RetentionSettings> {
    let settings = RetentionSettings {
        mode,
        audio_retention_days: days,
    };
    settings.validate()?;
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        SettingsRepo::set_retention_mode(&tx, mode.as_str())?;
        SettingsRepo::set_audio_retention_days(&tx, days)?;
        if mode != RetentionMode::Days {
            MeetingsRepo::clear_all_audio_delete_after(&tx)?;
        }
        tx.commit()?;
        Ok(())
    })?;
    Ok(settings)
}

/// Remove one meeting's audio after a successful processing run.
///
/// The mode is read now, at completion time: switching to `keep` mid-run
/// cancels the removal, and switching to `after_processing` applies to the
/// current run. Failure is returned to the caller, which logs a stable code
/// and keeps the job successful. Only the normalized WAV is touched.
pub fn remove_audio_after_success(
    db: &Database,
    audio_dir: &Path,
    meeting_id: &str,
) -> RetentionResult<bool> {
    let settings = db.with_conn(|conn| RetentionSettings::load(conn))?;
    if settings.mode != RetentionMode::AfterProcessing {
        return Ok(false);
    }
    match remove_audio_file(audio_dir, meeting_id)? {
        Removal::Deleted | Removal::Missing => {
            db.with_conn(|conn| MeetingsRepo::clear_audio_path(conn, meeting_id))?;
            Ok(true)
        }
        Removal::Skipped => Ok(false),
    }
}
