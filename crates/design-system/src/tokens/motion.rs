//! How long things move. `SwiftUI` keeps these inside the views; they're tokens here so the gallery
//! and tests/tokens.rs can name them.

use std::time::Duration;

/// One beat of a running or needs-input status dot's pulse (`StatusDot.swift`).
pub const STATUS_DOT_PULSE: Duration = Duration::from_millis(1600);

/// Every duration with the Swift file it comes from.
pub const ALL: [(&str, Duration); 1] = [("StatusDot", STATUS_DOT_PULSE)];

/// `SwiftUI`'s `.easeOut`: CSS's `cubic-bezier(0, 0, 0.58, 1)`, `progress` and the result in 0…1.
pub fn ease_out(progress: f32) -> f32 {
    // Control points (0, 0) and (0.58, 1): x(t) = 3(1-t)t²·0.58 + t³ and y(t) = 3(1-t)t² + t³.
    // x is monotonic, so bisection finds the t where x(t) = progress.
    let x = |t: f32| 3.0 * (1.0 - t) * t * t * 0.58 + t * t * t;
    let y = |t: f32| 3.0 * (1.0 - t) * t * t + t * t * t;
    let progress = progress.clamp(0.0, 1.0);
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..32 {
        let mid = f32::midpoint(low, high);
        if x(mid) < progress {
            low = mid;
        } else {
            high = mid;
        }
    }
    y(f32::midpoint(low, high))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_starts_fast_and_lands_on_one() {
        assert!(ease_out(0.0).abs() < 1e-4);
        assert!((ease_out(1.0) - 1.0).abs() < 1e-4);
        // Ahead of linear all the way.
        for step in 1..10_u8 {
            let t = f32::from(step) / 10.0;
            assert!(ease_out(t) > t, "{t}");
        }
    }
}
