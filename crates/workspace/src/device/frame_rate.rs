use std::time::{Duration, SystemTime};

/// How fast frames arrive, over the last few seconds of their capture times, for the mirror's
/// tooltip.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameRate {
    captures: Vec<SystemTime>,
}

impl FrameRate {
    /// Long enough to smooth the driver's jitter, short enough to show a stall.
    pub const WINDOW: Duration = Duration::from_secs(2);

    /// Frames a second, once two frames fall in the window.
    pub fn per_second(&self) -> Option<f64> {
        let (first, last) = (self.captures.first()?, self.captures.last()?);
        let span = last.duration_since(*first).ok().filter(|s| !s.is_zero())?;
        #[expect(
            clippy::cast_precision_loss,
            reason = "a handful of frames: far below where `f64` loses precision"
        )]
        let intervals = (self.captures.len() - 1) as f64;
        Some(intervals / span.as_secs_f64())
    }

    pub fn record(&mut self, captured_at: SystemTime) {
        self.captures.push(captured_at);
        self.captures.retain(|capture| {
            captured_at
                .duration_since(*capture)
                .map_or(true, |age| age <= Self::WINDOW)
        });
    }
}
