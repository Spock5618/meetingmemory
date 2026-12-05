//! Per-meeting audio deadlines in canonical UTC.

use crate::queue::time::{add_ms, parse_rfc3339_ms};

use super::MAX_AUDIO_RETENTION_DAYS;
use super::error::{RetentionError, RetentionResult};

/// Milliseconds in one day.
pub const DAY_MS: i64 = 86_400_000;

/// Compute the deletion deadline for a new meeting.
///
/// `days == 0` disables automatic deletion and returns `None`. Values above
/// `MAX_AUDIO_RETENTION_DAYS` and malformed `now` timestamps are rejected; a
/// missing or invalid deadline must never delete audio.
pub fn deadline_for(now: &str, days: u32) -> RetentionResult<Option<String>> {
    if days > MAX_AUDIO_RETENTION_DAYS {
        return Err(RetentionError::InvalidRetentionDays(days));
    }
    if days == 0 {
        return Ok(None);
    }
    if parse_rfc3339_ms(now).is_none() {
        return Err(RetentionError::InvalidTimestamp);
    }
    add_ms(now, i64::from(days) * DAY_MS)
        .map(Some)
        .ok_or(RetentionError::InvalidTimestamp)
}
