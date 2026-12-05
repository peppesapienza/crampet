//! The JSON shapes Swift's `Codable` gives the Foundation types this context's values hold, so a
//! snapshot, a trace or a crash report reads and writes as the Swift build's session files do
//! (13 §2). Each is a `#[serde(with = …)]` module.

/// `Date` as `JSONEncoder.sessionFiles` writes it (`.iso8601`): `2026-12-05T10:00:00Z`, whole
/// seconds in UTC. Reading takes `Z` or an offset (`+01:00`, `+0100`) and, like Foundation,
/// refuses fractional seconds.
pub mod iso8601 {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(date: &SystemTime, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&format(*date))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SystemTime, D::Error> {
        let raw = String::deserialize(deserializer)?;
        parse(&raw).ok_or_else(|| serde::de::Error::custom(format!("not an ISO 8601 date: {raw}")))
    }

    /// Seconds since 1970, rounded down, as Foundation's formatter truncates.
    fn seconds(date: SystemTime) -> i64 {
        match date.duration_since(UNIX_EPOCH) {
            Ok(after) => i64::try_from(after.as_secs()).unwrap_or(i64::MAX),
            Err(before) => {
                let before = before.duration();
                let whole = i64::try_from(before.as_secs()).unwrap_or(i64::MAX);
                if before.subsec_nanos() > 0 {
                    -whole - 1
                } else {
                    -whole
                }
            }
        }
    }

    pub fn format(date: SystemTime) -> String {
        let seconds = seconds(date);
        let (days, second_of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
        let (year, month, day) = civil(days);
        format!(
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
            second_of_day / 3600,
            second_of_day % 3600 / 60,
            second_of_day % 60
        )
    }

    pub fn parse(raw: &str) -> Option<SystemTime> {
        let bytes = raw.as_bytes();
        if bytes.len() < 20 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' {
            return None;
        }
        if bytes[13] != b':' || bytes[16] != b':' {
            return None;
        }
        let number = |range: std::ops::Range<usize>| -> Option<i64> {
            let digits = raw.get(range)?;
            digits
                .bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| digits.parse().ok())?
        };
        let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
        let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
        if !(1..=12).contains(&month)
            || !(1..=days_in_month(year, month)).contains(&day)
            || hour > 23
            || minute > 59
            || second > 59
        {
            return None;
        }
        let offset = match &raw[19..] {
            "Z" => 0,
            zone => {
                let sign = match zone.as_bytes().first()? {
                    b'+' => 1,
                    b'-' => -1,
                    _ => return None,
                };
                let digits = zone[1..].replace(':', "");
                if digits.len() != 4
                    || zone.len() > 6
                    || !digits.bytes().all(|b| b.is_ascii_digit())
                {
                    return None;
                }
                let (hours, minutes): (i64, i64) =
                    (digits[..2].parse().ok()?, digits[2..].parse().ok()?);
                sign * (hours * 3600 + minutes * 60)
            }
        };
        let seconds =
            days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second
                - offset;
        let magnitude = Duration::from_secs(seconds.unsigned_abs());
        if seconds >= 0 {
            UNIX_EPOCH.checked_add(magnitude)
        } else {
            UNIX_EPOCH.checked_sub(magnitude)
        }
    }

    fn is_leap(year: i64) -> bool {
        (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
    }

    fn days_in_month(year: i64, month: i64) -> i64 {
        match month {
            2 if is_leap(year) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    /// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
    fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
        let year = if month <= 2 { year - 1 } else { year };
        let era = year.div_euclid(400);
        let year_of_era = year - era * 400;
        let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }

    /// The date `days` after 1970-01-01.
    fn civil(days: i64) -> (i64, i64, i64) {
        let days = days + 719_468;
        let era = days.div_euclid(146_097);
        let day_of_era = days - era * 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted_month = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
        let month = if shifted_month < 10 {
            shifted_month + 3
        } else {
            shifted_month - 9
        };
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        (year, month, day)
    }
}

/// Swift's `Duration`: `[high, low]`, the two halves of its 128-bit count of attoseconds
/// (`1.5 s` is `[0,1500000000000000000]`). Only non-negative durations exist here.
pub mod swift_duration {
    use std::time::Duration;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    const ATTOSECONDS_PER_NANOSECOND: i128 = 1_000_000_000;

    pub fn serialize<S: Serializer>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        let attoseconds =
            i128::try_from(duration.as_nanos()).unwrap_or(i128::MAX) * ATTOSECONDS_PER_NANOSECOND;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let halves = ((attoseconds >> 64) as i64, attoseconds as u64);
        halves.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        let (high, low) = <(i64, u64)>::deserialize(deserializer)?;
        let attoseconds = (i128::from(high) << 64) | i128::from(low);
        let nanoseconds = u64::try_from(attoseconds / ATTOSECONDS_PER_NANOSECOND)
            .map_err(|_| serde::de::Error::custom("a negative or too long duration"))?;
        Ok(Duration::from_nanos(nanoseconds))
    }
}

/// A local file as a `file://` URL, the way Foundation's `JSONEncoder` writes a file `URL`
/// (`file:///tmp/a%20b/report.ips`): its path percent-encoded outside RFC 3986's path
/// characters. Windows paths are written with forward slashes after a leading `/`.
pub mod file_url {
    use std::fmt::Write as _;
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Deserializer, Serializer};

    /// What Foundation's `urlPathAllowed` leaves as it is.
    fn is_allowed(byte: u8) -> bool {
        byte.is_ascii_alphanumeric() || b"!$&'()*+,-./:;=@_~".contains(&byte)
    }

    pub fn format(path: &Path) -> String {
        let path = path.to_string_lossy().replace('\\', "/");
        let mut url = String::from("file://");
        if !path.starts_with('/') {
            url.push('/');
        }
        for byte in path.bytes() {
            if is_allowed(byte) {
                url.push(char::from(byte));
            } else {
                let _ = write!(url, "%{byte:02X}");
            }
        }
        url
    }

    pub fn parse(raw: &str) -> Option<PathBuf> {
        let encoded = raw.strip_prefix("file://")?;
        let mut bytes = Vec::with_capacity(encoded.len());
        let mut rest = encoded.as_bytes();
        while let Some((&first, tail)) = rest.split_first() {
            if first == b'%' {
                let hex = std::str::from_utf8(tail.get(..2)?).ok()?;
                bytes.push(u8::from_str_radix(hex, 16).ok()?);
                rest = &tail[2..];
            } else {
                bytes.push(first);
                rest = tail;
            }
        }
        let path = String::from_utf8(bytes).ok()?;
        // `/C:/…` is a Windows drive path.
        let path = match path.as_bytes() {
            [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() && cfg!(windows) => {
                path[1..].to_owned()
            }
            _ => path,
        };
        Some(PathBuf::from(path))
    }

    pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&format(path))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        let raw = String::deserialize(deserializer)?;
        parse(&raw).ok_or_else(|| serde::de::Error::custom(format!("not a file URL: {raw}")))
    }
}

use std::fmt::Write as _;

/// `String.debugDescription`: double-quoted, with `\`, `"` and `'` escaped, `\0 \t \n \r`, and
/// other ASCII control characters as `\u{XX}`; everything else as it is.
pub(crate) fn swift_debug_quoted(string: &str) -> String {
    let mut quoted = String::from("\"");
    for character in string.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '\'' => quoted.push_str("\\'"),
            '"' => quoted.push_str("\\\""),
            '\0' => quoted.push_str("\\0"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            c if c.is_ascii_control() => {
                let _ = write!(quoted, "\\u{{{:02X}}}", u32::from(c));
            }
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}
