//! The timestamps simctl's tools print, read as Swift's `Date(simctlTimestamp:)` reads them.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `2026-10-03 12:44:16.158324+1000` (log) or `2026-10-03 12:44:16.3111 +1000` (crash
/// reports). Like Foundation's ISO 8601 style with fractional seconds, the fraction is optional
/// and the offset may be `Z`, `+HHMM` or `+HH:MM`.
pub(crate) fn parse_simctl_timestamp(text: &str) -> Option<SystemTime> {
    let text = text.replace(" +", "+").replace(" -", "-");
    let (date, time) = text.split_once(' ')?;
    let mut date = date.split('-');
    let year: i64 = digits(date.next()?, 4)?;
    let month: i64 = digits(date.next()?, 2)?;
    let day: i64 = digits(date.next()?, 2)?;
    if date.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let zone_start = time.find(['+', '-', 'Z'])?;
    let (clock, zone) = time.split_at(zone_start);
    let (hms, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let mut hms = hms.split(':');
    let hour: i64 = digits(hms.next()?, 2)?;
    let minute: i64 = digits(hms.next()?, 2)?;
    let second: i64 = digits(hms.next()?, 2)?;
    if hms.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let nanos = fraction_nanos(fraction, clock.contains('.'))?;
    let offset = zone_offset(zone)?;

    let seconds =
        days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset;
    let whole = u64::try_from(seconds).ok()?;
    Some(UNIX_EPOCH + Duration::new(whole, nanos))
}

fn digits(part: &str, count: usize) -> Option<i64> {
    (part.len() == count && part.bytes().all(|b| b.is_ascii_digit()))
        .then(|| part.parse().ok())
        .flatten()
}

fn fraction_nanos(fraction: &str, has_point: bool) -> Option<u32> {
    if !has_point {
        return Some(0);
    }
    if fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let padded: String = fraction
        .chars()
        .chain(std::iter::repeat('0'))
        .take(9)
        .collect();
    padded.parse().ok()
}

/// Seconds east of UTC.
fn zone_offset(zone: &str) -> Option<i64> {
    if zone == "Z" {
        return Some(0);
    }
    let sign = match zone.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let rest = zone[1..].replace(':', "");
    let hours = digits(rest.get(..2)?, 2)?;
    let minutes = digits(rest.get(2..)?, 2)?;
    Some(sign * (hours * 3600 + minutes * 60))
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}
