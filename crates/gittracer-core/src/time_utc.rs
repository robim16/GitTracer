use std::time::{SystemTime, UNIX_EPOCH};

/// Formats a Unix timestamp in seconds as ISO-8601 UTC (`YYYY-MM-DDTHH:MM:SSZ`) without panicking.
#[must_use]
pub fn format_unix_seconds_utc(unix_seconds: i64) -> String {
    let days = unix_seconds.div_euclid(86_400);
    let secs_of_day = unix_seconds.rem_euclid(86_400);

    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Returns the current system clock timestamp formatted as ISO-8601 UTC (`YYYY-MM-DDTHH:MM:SSZ`).
#[must_use]
pub fn now_utc_iso8601() -> String {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => {
            let secs = i64::try_from(duration.as_secs()).unwrap_or(i64::MAX);
            format_unix_seconds_utc(secs)
        }
        Err(err) => {
            let secs = i64::try_from(err.duration().as_secs()).unwrap_or(0);
            format_unix_seconds_utc(secs.saturating_neg())
        }
    }
}

/// Converts days since `1970-01-01` into proleptic Gregorian `(year, month, day)`.
/// Uses Howard Hinnant's civil-from-days algorithm with saturating arithmetic so no overflow panics occur.
const fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch.saturating_add(719_468);
    let era = if z >= 0 { z } else { z.saturating_sub(146_096) } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = y + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::format_unix_seconds_utc;

    #[test]
    fn formats_epoch_leap_and_negative_timestamps_in_utc() {
        assert_eq!(format_unix_seconds_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(
            format_unix_seconds_utc(1_767_261_600),
            "2026-01-01T10:00:00Z"
        );
        assert_eq!(
            format_unix_seconds_utc(1_709_251_199),
            "2024-02-29T23:59:59Z"
        );
        assert_eq!(format_unix_seconds_utc(-86_400), "1969-12-31T00:00:00Z");
    }
}
