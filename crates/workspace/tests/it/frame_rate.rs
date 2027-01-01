use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crampet_workspace::device::FrameRate;

fn start() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_000)
}

fn at(seconds: f64) -> SystemTime {
    start() + Duration::from_secs_f64(seconds)
}

#[test]
fn the_rate_is_of_the_captures_inside_the_window() {
    // Given capture times in seconds, and the rate they make
    let quick = (0..8).map(|frame| f64::from(frame) * 0.1);
    for (name, captures, expected) in [
        ("none", vec![], None),
        ("one frame says nothing", vec![0.0], None),
        (
            "intervals are counted",
            (0..9).map(|frame| f64::from(frame) * 0.125).collect(),
            Some(8.0),
        ),
        (
            "a stall forgets the quick frames before it",
            quick.chain([10.0, 11.0]).collect(),
            Some(1.0),
        ),
    ] {
        let mut rate = FrameRate::default();

        // When they're recorded
        for seconds in captures {
            rate.record(at(seconds));
        }

        // Then the rate is the window's
        assert_eq!(rate.per_second(), expected, "{name}");
    }
}
