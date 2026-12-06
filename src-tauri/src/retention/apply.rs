//! Apply a new global retention default to existing meetings.
//!
//! Saving the setting never deletes audio. This module implements the explicit
//! "apply to existing" action: it recalculates each deadline and runs one
//! cleanup afterwards.

use std::path::Path;

use crate::db::Database;
use crate::db::meetings::MeetingsRepo;
use crate::queue::time::{format_rfc3339_ms, parse_rfc3339_ms};

use super::deadline::DAY_MS;
use super::error::{RetentionError, RetentionResult};
use super::{CleanupReport, MAX_AUDIO_RETENTION_DAYS, RetentionSettings, cleanup};

/// Preview of a retention change before the user confirms it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionPreview {
    pub days: u32,
    pub affected: usize,
    pub expired: usize,
    pub skipped_busy: usize,
}

/// Result of applying a retention change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionApplyReport {
    pub days: u32,
    pub updated: usize,
    pub expired: usize,
    pub skipped_busy: usize,
    pub cleanup: CleanupReport,
}

/// Compute how many meetings a change affects and how many become expired
/// immediately.
pub fn preview(db: &Database, days: u32, now: &str) -> RetentionResult<RetentionPreview> {
    validate(days)?;
    let now_ms = parse_rfc3339_ms(now).ok_or(RetentionError::InvalidTimestamp)?;
    let old = db.with_conn(|conn| RetentionSettings::load(conn))?;
    let targets = db.with_conn(|conn| MeetingsRepo::list_retention_targets(conn))?;

    let mut expired = 0;
    for target in &targets {
        if let Some(deadline) = recompute(
            target.audio_delete_after.as_deref(),
            old.audio_retention_days,
            days,
            now_ms,
        )? && deadline <= now_ms
        {
            expired += 1;
        }
    }
    let skipped_busy = db.with_conn(|conn| MeetingsRepo::count_audio_with_active_job(conn))?;
    Ok(RetentionPreview {
        days,
        affected: targets.len(),
        expired,
        skipped_busy: usize::try_from(skipped_busy).unwrap_or(usize::MAX),
    })
}

/// Recalculate deadlines for all eligible meetings and run one cleanup.
pub fn apply_to_existing(
    db: &Database,
    audio_dir: &Path,
    days: u32,
    now: &str,
) -> RetentionResult<RetentionApplyReport> {
    validate(days)?;
    let now_ms = parse_rfc3339_ms(now).ok_or(RetentionError::InvalidTimestamp)?;
    let old = db.with_conn(|conn| RetentionSettings::load(conn))?;
    let targets = db.with_conn(|conn| MeetingsRepo::list_retention_targets(conn))?;

    let mut deadlines = Vec::with_capacity(targets.len());
    let mut expired = 0;
    for target in &targets {
        let deadline = recompute(
            target.audio_delete_after.as_deref(),
            old.audio_retention_days,
            days,
            now_ms,
        )?;
        if deadline.is_some_and(|deadline| deadline <= now_ms) {
            expired += 1;
        }
        deadlines.push((target.id.clone(), deadline.map(format_rfc3339_ms)));
    }
    let updated = deadlines.len();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        for (id, deadline) in &deadlines {
            MeetingsRepo::update_audio_delete_after(&tx, id, deadline.as_deref())?;
        }
        tx.commit()?;
        Ok(())
    })?;
    let skipped_busy = db.with_conn(|conn| MeetingsRepo::count_audio_with_active_job(conn))?;
    let cleanup = cleanup(db, audio_dir, now)?;
    Ok(RetentionApplyReport {
        days,
        updated,
        expired,
        skipped_busy: usize::try_from(skipped_busy).unwrap_or(usize::MAX),
        cleanup,
    })
}

fn validate(days: u32) -> RetentionResult<()> {
    if days > MAX_AUDIO_RETENTION_DAYS {
        return Err(RetentionError::InvalidRetentionDays(days));
    }
    Ok(())
}

/// New deadline in epoch milliseconds. `0` clears the deadline.
fn recompute(
    old_deadline: Option<&str>,
    old_days: u32,
    new_days: u32,
    now_ms: i64,
) -> RetentionResult<Option<i64>> {
    if new_days == 0 {
        return Ok(None);
    }
    let base_ms = match old_deadline {
        Some(deadline) if old_days > 0 => {
            parse_rfc3339_ms(deadline).ok_or(RetentionError::InvalidTimestamp)?
                - i64::from(old_days) * DAY_MS
        }
        _ => now_ms,
    };
    Ok(Some(base_ms.saturating_add(i64::from(new_days) * DAY_MS)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recompute_moves_the_deadline_by_the_delta() {
        let now = parse_rfc3339_ms("2026-12-05T00:00:00Z").expect("now");
        let old_deadline = "2026-12-12T00:00:00Z";
        let deadline = recompute(Some(old_deadline), 7, 3, now)
            .expect("deadline")
            .expect("some");
        assert_eq!(format_rfc3339_ms(deadline), "2026-12-08T00:00:00Z");
    }

    #[test]
    fn disabled_or_missing_old_deadline_uses_now() {
        let now = parse_rfc3339_ms("2026-12-05T00:00:00Z").expect("now");
        let deadline = recompute(None, 7, 3, now).expect("deadline").expect("some");
        assert_eq!(format_rfc3339_ms(deadline), "2026-12-08T00:00:00Z");

        let deadline = recompute(Some("2026-12-12T00:00:00Z"), 0, 3, now)
            .expect("deadline")
            .expect("some");
        assert_eq!(format_rfc3339_ms(deadline), "2026-12-08T00:00:00Z");
    }

    #[test]
    fn zero_days_clears_the_deadline() {
        let now = parse_rfc3339_ms("2026-12-05T00:00:00Z").expect("now");
        assert_eq!(
            recompute(Some("2026-12-12T00:00:00Z"), 7, 0, now).expect("deadline"),
            None
        );
    }
}
