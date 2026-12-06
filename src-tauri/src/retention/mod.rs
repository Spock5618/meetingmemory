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

use crate::db::meetings::MeetingsRepo;
use crate::db::settings::SettingsRepo;
use crate::db::{Database, DbResult};
use crate::queue::time::parse_rfc3339_ms;

pub use apply::{RetentionApplyReport, RetentionPreview, apply_to_existing, preview};
pub use deadline::deadline_for;
pub use error::{RetentionError, RetentionResult};
pub use files::{Removal, remove_audio_file};

use files::cleanup_audio_dir;

/// Default lifetime of normalized audio.
pub const DEFAULT_AUDIO_RETENTION_DAYS: u32 = 7;
/// Upper bound accepted from settings.
pub const MAX_AUDIO_RETENTION_DAYS: u32 = 3650;
/// Leftover `.wav.part` files younger than this are left to an active import.
pub const PARTIAL_MAX_AGE_MS: i64 = 24 * 60 * 60 * 1_000;

/// Audio retention settings read from the `settings` table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionSettings {
    pub audio_retention_days: u32,
}

impl Default for RetentionSettings {
    fn default() -> Self {
        Self {
            audio_retention_days: DEFAULT_AUDIO_RETENTION_DAYS,
        }
    }
}

impl RetentionSettings {
    /// Read `audio_retention_days`; a missing key means the default 7 days.
    pub fn load(conn: &Connection) -> DbResult<Self> {
        Ok(Self {
            audio_retention_days: SettingsRepo::audio_retention_days(conn)?
                .unwrap_or(DEFAULT_AUDIO_RETENTION_DAYS),
        })
    }

    pub fn validate(self) -> RetentionResult<()> {
        if self.audio_retention_days > MAX_AUDIO_RETENTION_DAYS {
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
    if settings.audio_retention_days > 0 {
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
