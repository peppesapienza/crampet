//! Dates as Foundation writes them in `en_US`, read in the system's time zone (`TimeZone.current`).
//! Each function has an `_in` twin that takes the zone, for tests and previews.

use std::time::SystemTime;

use jiff::Timestamp;
pub use jiff::tz::TimeZone;

/// Foundation puts a narrow no-break space before `AM`/`PM` since macOS 13.
const MERIDIEM_SPACE: char = '\u{202F}';

/// `now`, `4m`, `2h`, `3d`, then `Dec 12`: a sidebar row's age, as the prototype writes it.
pub fn age(date: SystemTime, now: SystemTime) -> String {
    age_in(date, now, &TimeZone::system())
}

pub fn age_in(date: SystemTime, now: SystemTime, zone: &TimeZone) -> String {
    let seconds = now.duration_since(date).unwrap_or_default().as_secs();
    match seconds {
        0..60 => "now".to_owned(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        86_400..604_800 => format!("{}d", seconds / 86_400),
        _ => format_in(date, zone, "%b %-d"),
    }
}

/// `Dec 12, 2026 at 1:40 AM`: `formatted(date: .abbreviated, time: .shortened)`.
pub fn date_time(date: SystemTime) -> String {
    date_time_in(date, &TimeZone::system())
}

pub fn date_time_in(date: SystemTime, zone: &TimeZone) -> String {
    format_in(
        date,
        zone,
        &format!("%b %-d, %Y at %-I:%M{MERIDIEM_SPACE}%p"),
    )
}

/// `14:03:07`: a log line's time.
pub fn clock(date: SystemTime) -> String {
    clock_in(date, &TimeZone::system())
}

pub fn clock_in(date: SystemTime, zone: &TimeZone) -> String {
    format_in(date, zone, "%H:%M:%S")
}

fn format_in(date: SystemTime, zone: &TimeZone, format: &str) -> String {
    // A `SystemTime` past jiff's range (years ±9999) can't come from a session log.
    Timestamp::try_from(date)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .to_zoned_datetime(zone.clone())
        .strftime(format)
        .to_string()
}

/// `2 minutes ago`, `yesterday`, `last week`: `.relative(presentation: .named)`, with
/// `abbreviated` its `unitsStyle: .abbreviated` (`2 mins ago`). Foundation counts days by the
/// calendar; this counts them by 24 hours.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "seconds and days, positive and far below 2^52"
)]
pub fn relative(date: SystemTime, now: SystemTime, abbreviated: bool) -> String {
    let (seconds, future) = match now.duration_since(date) {
        Ok(past) => (past.as_secs_f64(), false),
        Err(ahead) => (ahead.duration().as_secs_f64(), true),
    };
    let round = |value: f64| value.round().max(1.0) as u64;
    let (count, unit, short, last) = if seconds < 59.5 {
        (seconds.round() as u64, "second", "sec", None)
    } else if seconds < 3570. {
        (round(seconds / 60.), "minute", "min", None)
    } else if seconds < 84_600. {
        (round(seconds / 3600.), "hour", "hr", None)
    } else {
        let days = round(seconds / 86_400.);
        if days < 7 {
            (days, "day", "day", Some(("yesterday", "tomorrow")))
        } else if days < 28 {
            (
                round(days as f64 / 7.),
                "week",
                "wk",
                Some(("last week", "next week")),
            )
        } else if days < 365 {
            (
                round(days as f64 / 30.),
                "month",
                "mo",
                Some(("last month", "next month")),
            )
        } else {
            (
                round(days as f64 / 365.),
                "year",
                "yr",
                Some(("last year", "next year")),
            )
        }
    };
    if count == 1
        && let Some((past, ahead)) = last
    {
        let named = if future { ahead } else { past };
        return match (abbreviated, unit) {
            (true, "week") => named.replace("week", "wk"),
            (true, "month") => named.replace("month", "mo"),
            (true, "year") => named.replace("year", "yr"),
            _ => named.to_owned(),
        };
    }
    let unit = if abbreviated { short } else { unit };
    // Foundation's abbreviations take an `s` too, but `mo` doesn't.
    let plural = if count == 1 || unit == "mo" { "" } else { "s" };
    if future {
        format!("in {count} {unit}{plural}")
    } else {
        format!("{count} {unit}{plural} ago")
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    fn melbourne() -> TimeZone {
        TimeZone::get("Australia/Melbourne").expect("the tz database has Melbourne")
    }

    #[test]
    fn ages_count_up_then_give_the_local_date() {
        let now = UNIX_EPOCH + Duration::from_mins(29_950_000);
        let ago = |s| now - Duration::from_secs(s);
        assert_eq!(age_in(ago(59), now, &TimeZone::UTC), "now");
        assert_eq!(age_in(ago(4 * 60), now, &TimeZone::UTC), "4m");
        assert_eq!(age_in(ago(2 * 3600), now, &TimeZone::UTC), "2h");
        assert_eq!(age_in(ago(3 * 86_400), now, &TimeZone::UTC), "3d");
        assert_eq!(age_in(ago(30 * 86_400), now, &TimeZone::UTC), "Nov 11");
        // 14:40 UTC on Nov 11 is past midnight in Melbourne.
        assert_eq!(age_in(ago(30 * 86_400), now, &melbourne()), "Nov 12");
        assert_eq!(
            age_in(now + Duration::from_secs(5), now, &TimeZone::UTC),
            "now"
        );
    }

    #[test]
    fn relative_dates_name_the_nearest_unit() {
        let now = UNIX_EPOCH + Duration::from_mins(29_950_000);
        let ago = |s| now - Duration::from_secs(s);
        let cases = [
            (10, "10 seconds ago", "10 secs ago"),
            (60, "1 minute ago", "1 min ago"),
            (125, "2 minutes ago", "2 mins ago"),
            (3599, "1 hour ago", "1 hr ago"),
            (7200, "2 hours ago", "2 hrs ago"),
            (86_399, "yesterday", "yesterday"),
            (172_800, "2 days ago", "2 days ago"),
            (604_800, "last week", "last wk"),
            (1_209_600, "2 weeks ago", "2 wks ago"),
            (2_592_000, "last month", "last mo"),
            (31_536_000, "last year", "last yr"),
            (63_072_000, "2 years ago", "2 yrs ago"),
        ];
        for (seconds, named, abbreviated) in cases {
            assert_eq!(relative(ago(seconds), now, false), named, "{seconds} s");
            assert_eq!(
                relative(ago(seconds), now, true),
                abbreviated,
                "{seconds} s"
            );
        }
        assert_eq!(
            relative(now + Duration::from_secs(5), now, false),
            "in 5 seconds"
        );
    }

    #[test]
    fn dates_read_in_the_given_zone_as_foundation_writes_them() {
        let date = UNIX_EPOCH + Duration::from_mins(29_950_000);
        assert_eq!(
            date_time_in(date, &TimeZone::UTC),
            "Dec 11, 2026 at 2:40\u{202F}PM"
        );
        assert_eq!(
            date_time_in(date, &melbourne()),
            "Dec 12, 2026 at 1:40\u{202F}AM"
        );
        assert_eq!(clock_in(date, &TimeZone::UTC), "14:40:00");
        assert_eq!(clock_in(date, &melbourne()), "01:40:00");
        assert_eq!(
            date_time_in(UNIX_EPOCH, &TimeZone::UTC),
            "Jan 1, 1970 at 12:00\u{202F}AM"
        );
        let leap = UNIX_EPOCH + Duration::from_hours(264_384);
        assert_eq!(
            date_time_in(leap, &TimeZone::UTC),
            "Feb 29, 2000 at 12:00\u{202F}AM"
        );
    }
}
