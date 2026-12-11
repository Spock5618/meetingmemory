//! Per-meeting audio deadlines in canonical UTC.

use crate::queue::time::{add_ms, parse_rfc3339_ms};

use super::MAX_AUDIO_RETENTION_DAYS;
use super::RetentionMode;
use super::error::{RetentionError, RetentionResult};

/// Milliseconds in one day.
pub const DAY_MS: i64 = 86_400_000;

/// Compute the deletion deadline for a new meeting.
///
/// Deadlines exist only in `Days` mode; `Keep` and `AfterProcessing` return
/// `None`. In `Days` mode the value must be `1..=MAX_AUDIO_RETENTION_DAYS`;
/// malformed `now` timestamps are rejected. A missing or invalid deadline
/// must never delete audio.
pub fn deadline_for(now: &str, mode: RetentionMode, days: u32) -> RetentionResult<Option<String>> {
    if mode != RetentionMode::Days {
        return Ok(None);
    }
    if days == 0 || days > MAX_AUDIO_RETENTION_DAYS {
        return Err(RetentionError::InvalidRetentionDays(days));
    }
    if parse_rfc3339_ms(now).is_none() {
        return Err(RetentionError::InvalidTimestamp);
    }
    add_ms(now, i64::from(days) * DAY_MS)
        .map(Some)
        .ok_or(RetentionError::InvalidTimestamp)
}
