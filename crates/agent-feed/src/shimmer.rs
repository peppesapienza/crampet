//! `Shimmer.swift`: a light that sweeps across an element while it's active, for work in
//! progress (shadcn's Shimmer).
//!
//! Swift masks the light by the content, so only the glyphs catch it. GPUI can't mask by an
//! element, so the band is the canvas colour: over a canvas background it shows on the glyphs
//! alone, which is where the feed's lines sit.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, App, ElementId, Pixels, Window, div, linear_color_stop,
    linear_gradient, px, relative, transparent_black,
};

use crampet_design_system::ActiveTheme;

/// One sweep.
pub const PERIOD: Duration = Duration::from_millis(1600);
/// The band's share of the width, and its least width.
pub const BAND_SHARE: f32 = 0.4;
pub const MIN_BAND: Pixels = px(32.);
/// The light's opacity at the band's middle.
pub const LIGHT_OPACITY: f32 = 0.75;

/// How far through a sweep the clock is at `elapsed`, from 0 up to 1.
pub fn progress_at(elapsed: Duration) -> f32 {
    let period = PERIOD.as_secs_f64();
    #[allow(clippy::cast_possible_truncation, reason = "a fraction of one")]
    let progress = (elapsed.as_secs_f64() % period / period) as f32;
    progress
}

/// The band's width over content `width` wide.
pub fn band_width(width: Pixels) -> Pixels {
    (width * BAND_SHARE).max(MIN_BAND)
}

/// The band's left edge at `progress`: just off the leading edge at 0, just off the trailing one
/// at 1.
pub fn band_offset(progress: f32, width: Pixels) -> Pixels {
    let band = band_width(width);
    -band + (width + band) * progress
}

/// Wraps an element in the sweeping light: `Shimmer::new("title", title).active(running)`.
#[derive(IntoElement)]
pub struct Shimmer {
    id: ElementId,
    child: AnyElement,
    active: bool,
    reduce_motion: bool,
}

impl std::fmt::Debug for Shimmer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shimmer")
            .field("id", &self.id)
            .field("active", &self.active)
            .finish_non_exhaustive()
    }
}

impl Shimmer {
    /// `id` keeps the animation across frames; it must be unique among siblings.
    pub fn new(id: impl Into<ElementId>, child: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            child: child.into_any_element(),
            active: true,
            reduce_motion: false,
        }
    }

    #[must_use]
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Still, as Swift is under Reduce Motion: the words say it's running too. GPUI doesn't read
    /// the setting yet, so the app passes it.
    #[must_use]
    pub fn reduce_motion(mut self, reduce: bool) -> Self {
        self.reduce_motion = reduce;
        self
    }
}

impl RenderOnce for Shimmer {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if !self.active || self.reduce_motion {
            return div().min_w_0().child(self.child);
        }
        let light = cx.theme().canvas().opacity(LIGHT_OPACITY);
        let clear = transparent_black();
        // GPUI's gradients have two stops: clear to light, then light to clear.
        let band = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(relative(BAND_SHARE))
            .min_w(MIN_BAND)
            .flex()
            .child(div().flex_1().h_full().bg(linear_gradient(
                90.,
                linear_color_stop(clear, 0.),
                linear_color_stop(light, 1.),
            )))
            .child(div().flex_1().h_full().bg(linear_gradient(
                90.,
                linear_color_stop(light, 0.),
                linear_color_stop(clear, 1.),
            )))
            .with_animation(
                self.id,
                Animation::new(PERIOD).repeat(),
                // `band_offset` in shares of the width.
                |band, progress| band.left(relative(-BAND_SHARE + (1. + BAND_SHARE) * progress)),
            );
        div()
            .relative()
            .min_w_0()
            .overflow_hidden()
            .child(self.child)
            .child(band)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sweep_takes_the_period_and_starts_over() {
        assert!(progress_at(Duration::ZERO).abs() < 1e-6);
        assert!((progress_at(Duration::from_millis(400)) - 0.25).abs() < 1e-6);
        assert!((progress_at(Duration::from_millis(1200)) - 0.75).abs() < 1e-6);
        assert!(progress_at(PERIOD).abs() < 1e-6);
        assert!((progress_at(Duration::from_millis(2000)) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn the_band_crosses_the_whole_width() {
        let width = px(200.);
        assert_eq!(band_width(width), px(80.));
        assert_eq!(band_offset(0., width), px(-80.));
        assert_eq!(band_offset(1., width), width);
        assert_eq!(band_offset(0.5, width), px(60.));
    }

    #[test]
    fn a_narrow_element_gets_the_least_band() {
        assert_eq!(band_width(px(40.)), MIN_BAND);
        assert_eq!(band_offset(0., px(40.)), -MIN_BAND);
    }
}
