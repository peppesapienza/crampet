//! `FrameRateTests.swift`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crampet_workspace::device::FrameRate;

fn start() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_000)
}

fn at(seconds: f64) -> SystemTime {
    start() + Duration::from_secs_f64(seconds)
}

#[test]
fn needs_two_frames_to_say_anything() {
    let mut rate = FrameRate::default();
    assert_eq!(rate.per_second(), None);
    rate.record(start());
    assert_eq!(rate.per_second(), None);
}

#[test]
fn counts_the_intervals_between_captures() {
    let mut rate = FrameRate::default();
    for frame in 0..9 {
        rate.record(at(f64::from(frame) * 0.125));
    }
    assert_eq!(rate.per_second(), Some(8.0));
}

#[test]
fn forgets_what_is_older_than_its_window() {
    let mut rate = FrameRate::default();
    for frame in 0..8 {
        rate.record(at(f64::from(frame) * 0.1));
    }
    // A stall, then a slow stream: the quick frames before it no longer count.
    rate.record(at(10.0));
    rate.record(at(11.0));
    assert_eq!(rate.per_second(), Some(1.0));
}
