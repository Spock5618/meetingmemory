//! Small RFC 3339 helpers for queue timestamps.
//!
//! The database stores timestamps as caller-supplied strings and compares them
//! lexicographically. The queue therefore always writes canonical UTC values
//! with second precision (`YYYY-MM-DDTHH:MM:SSZ`), which sort correctly in
//! SQLite without adding a date/time dependency.

use std::time::{SystemTime, UNIX_EPOCH};

/// Current UTC time in canonical RFC 3339 form.
pub fn now_rfc3339() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0);
    format_rfc3339_ms(millis)
}

/// Format Unix milliseconds as `YYYY-MM-DDTHH:MM:SSZ`.
///
/// Sub-second precision is intentionally discarded: retry delays are whole
/// seconds and the database only needs stable ordering.
pub fn format_rfc3339_ms(millis: i64) -> String {
    let seconds = millis.div_euclid(1_000);
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day % 3_600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Parse canonical `YYYY-MM-DDTHH:MM:SSZ` into Unix milliseconds.
pub fn parse_rfc3339_ms(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() != 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes[19] != b'Z'
    {
        return None;
    }

    let year = parse_digits(&bytes[0..4])?;
    let month = parse_digits(&bytes[5..7])?;
    let day = parse_digits(&bytes[8..10])?;
    let hour = parse_digits(&bytes[11..13])?;
    let minute = parse_digits(&bytes[14..16])?;
    let second = parse_digits(&bytes[17..19])?;

    if !(1..=12).contains(&month)
        || day < 1
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }

    let days = days_from_civil(year, month, day);
    Some((days * 86_400 + hour * 3_600 + minute * 60 + second) * 1_000)
}

/// Add a millisecond delta to a canonical timestamp.
pub fn add_ms(value: &str, delta_ms: i64) -> Option<String> {
    let base = parse_rfc3339_ms(value)?;
    Some(format_rfc3339_ms(base.saturating_add(delta_ms)))
}

fn parse_digits(bytes: &[u8]) -> Option<i64> {
    let mut value = 0_i64;
    for &byte in bytes {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value * 10 + i64::from(byte - b'0');
    }
    Some(value)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

// Howard Hinnant's civil-date algorithms, adjusted to Unix days.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let shifted_month = (month + 9) % 12;
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_round_trips() {
        assert_eq!(format_rfc3339_ms(0), "1970-01-01T00:00:00Z");
        assert_eq!(parse_rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
    }

    #[test]
    fn modern_timestamp_round_trips() {
        for value in [
            "2026-12-05T20:30:45Z",
            "2000-02-29T23:59:59Z",
            "1999-12-31T00:00:01Z",
        ] {
            let millis = parse_rfc3339_ms(value).expect("parse");
            assert_eq!(format_rfc3339_ms(millis), value);
        }
    }

    #[test]
    fn invalid_timestamps_are_rejected() {
        for value in [
            "2026-13-01T00:00:00Z",
            "2026-02-29T00:00:00Z",
            "2026-12-05T24:00:00Z",
            "2026-12-05T00:00:60Z",
            "2026-12-05 00:00:00Z",
            "2026-12-05T00:00:00+00:00",
            "",
        ] {
            assert!(parse_rfc3339_ms(value).is_none(), "{value}");
        }
    }

    #[test]
    fn add_ms_handles_day_boundaries() {
        assert_eq!(
            add_ms("2026-12-05T23:59:30Z", 30_000).as_deref(),
            Some("2026-12-06T00:00:00Z")
        );
        assert_eq!(
            add_ms("2026-12-31T23:59:59Z", 1_000).as_deref(),
            Some("2027-01-01T00:00:00Z")
        );
    }
}
