//! `crampet_primitives::wire`: dates and durations as Swift's `Codable` writes them.

use std::time::{Duration, UNIX_EPOCH};

use crampet_primitives::wire::{iso8601, swift_duration};

/// 2025-12-05T10:20:00Z.
const DATE: Duration = Duration::from_mins(29_415_500);

#[test]
fn a_date_is_written_in_whole_seconds_in_utc_and_read_with_any_offset() {
    // When / Then a date is written in whole UTC seconds and read with any offset
    assert_eq!(iso8601::format(UNIX_EPOCH + DATE), "2025-12-05T10:20:00Z");
    assert_eq!(
        iso8601::parse("2025-12-05T11:20:00+01:00"),
        Some(UNIX_EPOCH + DATE)
    );
}

#[test]
fn a_time_to_the_millisecond_keeps_the_milliseconds() {
    // Given a date with milliseconds
    let date = UNIX_EPOCH + DATE + Duration::from_millis(42);

    // When / Then milliseconds are kept, and a date without them is refused
    assert_eq!(iso8601::format_millis(date), "2025-12-05T10:20:00.042Z");
    assert_eq!(
        iso8601::parse_millis("2025-12-05T10:20:00.042Z"),
        Some(date)
    );
    assert_eq!(iso8601::parse_millis("2025-12-05T10:20:00Z"), None);
}

#[test]
fn a_duration_is_two_halves_of_attoseconds() {
    // Given a struct holding a duration, as Swift encodes it
    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct Timed(#[serde(with = "swift_duration")] Duration);

    // When it is encoded
    let json = serde_json::to_string(&Timed(Duration::from_secs(10))).unwrap();

    // Then it is two halves of attoseconds
    assert_eq!(json, "[0,10000000000000000000]");
    assert_eq!(
        serde_json::from_str::<Timed>("[1,0]").unwrap(),
        Timed(Duration::from_nanos(18_446_744_073))
    );
}

#[test]
fn a_duration_reads_as_swift_describes_it() {
    // When / Then a duration is described as Swift does
    assert_eq!(
        swift_duration::description(Duration::from_secs(10)),
        "10.0 seconds"
    );
    assert_eq!(
        swift_duration::description(Duration::from_millis(200)),
        "0.2 seconds"
    );
}
