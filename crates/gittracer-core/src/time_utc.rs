use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::CoreError;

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

/// Parses an ISO-8601 UTC or explicit-offset timestamp (or `YYYY-MM-DD` date) into Unix seconds.
///
/// For date-only inputs (`YYYY-MM-DD`), resolves to `00:00:00Z` when `end_of_day` is `false`
/// or `23:59:59Z` when `end_of_day` is `true`. Full timestamps must specify `Z` or `±HH:MM`.
pub fn parse_iso8601_to_unix_seconds(raw: &str, end_of_day: bool) -> Result<i64, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(invalid_date_err(
            raw,
            "La fecha está vacía. Usa formato ISO-8601 UTC (p. ej. '2026-01-15' o '2026-01-15T10:30:00Z').",
        ));
    }

    let bytes = trimmed.as_bytes();
    if bytes.len() == 10 {
        let (year, month, day) = parse_date_ymd(trimmed, raw)?;
        let days = days_from_civil(year, month, day);
        let secs_of_day = if end_of_day { 86_399_i64 } else { 0_i64 };
        return Ok(days.saturating_mul(86_400).saturating_add(secs_of_day));
    }

    if bytes.len() < 20 || bytes[10] != b'T' {
        return Err(invalid_date_err(
            raw,
            "Formato inválido. Usa 'YYYY-MM-DD', 'YYYY-MM-DDTHH:MM:SSZ' o 'YYYY-MM-DDTHH:MM:SS±HH:MM'.",
        ));
    }

    let (year, month, day) = parse_date_ymd(&trimmed[..10], raw)?;
    if bytes[13] != b':' || bytes[16] != b':' {
        return Err(invalid_date_err(
            raw,
            "La hora debe seguir el formato 'HH:MM:SS' con zona horaria explícita.",
        ));
    }

    let hour = parse_ascii_u32(&trimmed[11..13], raw, "hora")?;
    let minute = parse_ascii_u32(&trimmed[14..16], raw, "minuto")?;
    let second = parse_ascii_u32(&trimmed[17..19], raw, "segundo")?;
    if hour > 23 || minute > 59 || second > 59 {
        return Err(invalid_date_err(
            raw,
            "La hora, minuto o segundo está fuera de rango válido.",
        ));
    }

    let tz = &trimmed[19..];
    let offset_seconds: i64 = if tz == "Z" {
        0
    } else if tz.len() == 6 && (tz.as_bytes()[0] == b'+' || tz.as_bytes()[0] == b'-') {
        if tz.as_bytes()[3] != b':' {
            return Err(invalid_date_err(
                raw,
                "El desplazamiento horario debe seguir el formato '±HH:MM'.",
            ));
        }
        let off_h = parse_ascii_u32(&tz[1..3], raw, "zona horaria (horas)")?;
        let off_m = parse_ascii_u32(&tz[4..6], raw, "zona horaria (minutos)")?;
        if off_h > 23 || off_m > 59 {
            return Err(invalid_date_err(
                raw,
                "El desplazamiento horario está fuera de rango válido.",
            ));
        }
        let magnitude = i64::from(off_h) * 3_600 + i64::from(off_m) * 60;
        if tz.as_bytes()[0] == b'+' {
            magnitude
        } else {
            -magnitude
        }
    } else {
        return Err(invalid_date_err(
            raw,
            "La fecha completa debe incluir zona horaria explícita ('Z' o '±HH:MM').",
        ));
    };

    let days = days_from_civil(year, month, day);
    let local_secs = days
        .saturating_mul(86_400)
        .saturating_add(i64::from(hour) * 3_600)
        .saturating_add(i64::from(minute) * 60)
        .saturating_add(i64::from(second));

    // Convert local offset time to UTC: e.g. 12:00+02:00 == 10:00Z
    Ok(local_secs.saturating_sub(offset_seconds))
}

/// Parses an ISO-8601 date or timestamp bound and normalizes it to canonical UTC (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn parse_date_bound_utc(raw: &str, end_of_day: bool) -> Result<(i64, String), CoreError> {
    let unix = parse_iso8601_to_unix_seconds(raw, end_of_day)?;
    Ok((unix, format_unix_seconds_utc(unix)))
}

fn parse_date_ymd(slice: &str, original: &str) -> Result<(i64, u32, u32), CoreError> {
    let bytes = slice.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return Err(invalid_date_err(
            original,
            "La fecha debe seguir el formato 'YYYY-MM-DD'.",
        ));
    }
    let year_u = parse_ascii_u32(&slice[0..4], original, "año")?;
    let month = parse_ascii_u32(&slice[5..7], original, "mes")?;
    let day = parse_ascii_u32(&slice[8..10], original, "día")?;
    let year = i64::from(year_u);
    if !(1..=12).contains(&month) {
        return Err(invalid_date_err(
            original,
            "El mes debe estar entre 01 y 12.",
        ));
    }
    let max_day = days_in_month(year, month);
    if day == 0 || day > max_day {
        return Err(invalid_date_err(
            original,
            "El día no es válido para el mes y año indicados.",
        ));
    }
    Ok((year, month, day))
}

fn parse_ascii_u32(slice: &str, original: &str, field: &str) -> Result<u32, CoreError> {
    if !slice.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid_date_err(
            original,
            &format!("El componente '{field}' contiene caracteres no numéricos."),
        ));
    }
    slice
        .parse::<u32>()
        .map_err(|_| invalid_date_err(original, &format!("No se pudo interpretar '{field}'.")))
}

const fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

const fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn invalid_date_err(raw: &str, reason: &str) -> CoreError {
    CoreError::InvalidDateRange {
        from: Some(raw.to_owned()),
        to: None,
        reason: reason.to_owned(),
    }
}

/// Converts proleptic Gregorian `(year, month, day)` into days since `1970-01-01`.
/// Uses Howard Hinnant's days-from-civil algorithm.
const fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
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
    use super::{format_unix_seconds_utc, parse_date_bound_utc, parse_iso8601_to_unix_seconds};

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

    #[test]
    fn parses_date_only_utc_and_offset_timestamps() {
        let (start_unix, start_iso) =
            parse_date_bound_utc("2026-01-01", false).expect("valid start date");
        assert_eq!(start_iso, "2026-01-01T00:00:00Z");

        let (end_unix, end_iso) = parse_date_bound_utc("2026-01-01", true).expect("valid end date");
        assert_eq!(end_iso, "2026-01-01T23:59:59Z");
        assert_eq!(end_unix - start_unix, 86_399);

        assert_eq!(
            parse_iso8601_to_unix_seconds("2026-01-01T10:00:00Z", false).expect("utc ts"),
            1_767_261_600
        );
        assert_eq!(
            parse_iso8601_to_unix_seconds("2026-01-01T12:00:00+02:00", false).expect("offset +"),
            1_767_261_600
        );
        assert_eq!(
            parse_iso8601_to_unix_seconds("2026-01-01T05:00:00-05:00", false).expect("offset -"),
            1_767_261_600
        );
        assert_eq!(
            parse_date_bound_utc("2024-02-29T23:59:59Z", false)
                .expect("leap")
                .0,
            1_709_251_199
        );
    }

    #[test]
    fn rejects_invalid_dates_and_missing_timezone() {
        for bad in [
            "",
            "   ",
            "2026-02-30",
            "2025-02-29",
            "2026-13-01",
            "2026-01-01T10:00:00",
            "2026-01-01T25:00:00Z",
            "2026-01-01T10:00:00+25:00",
            "not-a-date",
        ] {
            assert!(
                parse_iso8601_to_unix_seconds(bad, false).is_err(),
                "expected error for '{bad}'"
            );
        }
    }
}
