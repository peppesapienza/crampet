//! A light that sweeps across a line of text while it's active, for work in
//! progress (shadcn's Shimmer).
//!
//! Only the glyphs should catch the light, and GPUI can't mask a paint by an element, so the light
//! is the text's own colour, run by run: each character is lit by the band over it, which is the
//! mask at the grain of a character.

use std::ops::Range;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, App, ElementId, HighlightStyle, Hsla, Pixels, SharedString,
    StyledText, Window, combine_highlights, div, px,
};
use unicode_segmentation::UnicodeSegmentation;

use crampet_design_system::{ActiveTheme, SelectableText, Typeface};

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
    #[expect(clippy::cast_possible_truncation, reason = "a fraction of one")]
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

/// How lit a point `at` (a share of the width) is at `progress`: 0 outside the band, rising to 1
/// at its middle, like a clear-light-clear gradient.
pub fn light_at(at: f32, progress: f32) -> f32 {
    let left = -BAND_SHARE + (1. + BAND_SHARE) * progress;
    let inside = (at - left) / BAND_SHARE;
    if (0. ..=1.).contains(&inside) {
        1. - (inside * 2. - 1.).abs()
    } else {
        0.
    }
}

/// Each character's colour at `progress`: `color` lit towards `light` by the band over it. A
/// character's place is its share of the characters, as the text's own width isn't known yet.
pub fn runs_at(
    text: &str,
    color: Hsla,
    light: Hsla,
    progress: f32,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let characters: Vec<(usize, &str)> = text.grapheme_indices(true).collect();
    #[expect(clippy::cast_precision_loss, reason = "a line's characters")]
    let count = characters.len().max(1) as f32;
    characters
        .into_iter()
        .enumerate()
        .filter_map(|(index, (start, character))| {
            #[expect(clippy::cast_precision_loss, reason = "a line's characters")]
            let at = (index as f32 + 0.5) / count;
            let lit = light_at(at, progress);
            (lit > 0.).then(|| {
                let tint = light.opacity(light.a * LIGHT_OPACITY * lit);
                (
                    start..start + character.len(),
                    HighlightStyle::color(color.blend(tint)),
                )
            })
        })
        .collect()
}

/// A line of text the light sweeps: `Shimmer::new("title", "Turning on dark mode", ink)`.
#[derive(Debug, IntoElement)]
pub struct Shimmer {
    id: ElementId,
    text: SharedString,
    color: Hsla,
    code: Option<Range<usize>>,
    active: bool,
    reduce_motion: bool,
    selectable: bool,
}

impl Shimmer {
    /// `id` keeps the animation across frames; it must be unique among siblings. `color` is the
    /// text's, which the light brightens.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>, color: Hsla) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            color,
            code: None,
            active: true,
            reduce_motion: false,
            selectable: false,
        }
    }

    /// The text can be selected and copied, as [`SelectableText`] is.
    #[must_use]
    pub fn selectable(mut self, selectable: bool) -> Self {
        self.selectable = selectable;
        self
    }

    /// The bytes of the text in the code face, such as the element an action names.
    #[must_use]
    pub fn code(mut self, range: Option<Range<usize>>) -> Self {
        self.code = range;
        self
    }

    #[must_use]
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Still, for Reduce Motion: the words say it's running too. GPUI doesn't read the setting
    /// yet, so the app passes it.
    #[must_use]
    pub fn reduce_motion(mut self, reduce: bool) -> Self {
        self.reduce_motion = reduce;
        self
    }
}

impl RenderOnce for Shimmer {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let line = div().min_w_0().truncate().text_color(self.color);
        let code = self.code;
        let still = !self.active || self.reduce_motion;
        let light = cx.theme().canvas();
        let (text, color) = (self.text.clone(), self.color);
        if self.selectable {
            let id = ElementId::NamedChild(self.id.clone().into(), "title".into());
            let selectable = SelectableText::new(id, text.clone()).code(code);
            if still {
                return line.child(selectable);
            }
            return line.child(selectable.with_animation(
                self.id,
                Animation::new(PERIOD).repeat(),
                move |selectable, progress| {
                    selectable.highlights(runs_at(&text, color, light, progress))
                },
            ));
        }
        let family: Vec<(Range<usize>, SharedString)> = code
            .clone()
            .map(|range| (range, Typeface::Mono.family().into()))
            .into_iter()
            .collect();
        let styled = StyledText::new(self.text.clone()).with_font_family_overrides(family);
        if still {
            return line.child(styled.with_highlights(split_at(Vec::new(), code)));
        }
        line.child(styled.with_animation(
            self.id,
            Animation::new(PERIOD).repeat(),
            move |styled, progress| {
                let lit = runs_at(&text, color, light, progress);
                styled.with_highlights(split_at(lit, code.clone()))
            },
        ))
    }
}

/// `highlights` with a run boundary at each end of `code`: GPUI changes a run's face only when
/// the whole run is inside the range.
fn split_at(
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    code: Option<Range<usize>>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let code = code.map(|range| (range, HighlightStyle::default()));
    combine_highlights(highlights, code).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sweep_takes_the_period_and_starts_over() {
        // When / Then progress is the share of the period, wrapping
        assert!(progress_at(Duration::ZERO).abs() < 1e-6);
        assert!((progress_at(Duration::from_millis(400)) - 0.25).abs() < 1e-6);
        assert!((progress_at(Duration::from_millis(1200)) - 0.75).abs() < 1e-6);
        assert!(progress_at(PERIOD).abs() < 1e-6);
        assert!((progress_at(Duration::from_millis(2000)) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn the_band_crosses_the_whole_width_and_has_a_least_size() {
        // Given a wide element and a narrow one
        for (width, band) in [(px(200.), px(80.)), (px(40.), MIN_BAND)] {
            // When / Then the band starts off its left and ends off its right
            assert_eq!(band_width(width), band, "{width:?}");
            assert_eq!(band_offset(0., width), -band, "{width:?}");
            assert_eq!(band_offset(1., width), width, "{width:?}");
        }
        assert_eq!(band_offset(0.5, px(200.)), px(60.));
    }

    #[test]
    fn only_the_characters_under_the_band_are_lit() {
        // When / Then light peaks under the band's middle
        // The band's middle is on the middle of the line half-way through a sweep.
        assert!((light_at(0.5, 0.5) - 1.).abs() < 1e-6);
        assert!(light_at(0.05, 0.5).abs() < 1e-6);
        assert!(light_at(0.95, 0.5).abs() < 1e-6);

        // Given a line half-way through a sweep
        let ink = gpui::black();
        let canvas = gpui::white();

        // When its runs are made
        let runs = runs_at("Turning on", ink, canvas, 0.5);

        // Then only its middle is lit, and nothing at the start
        assert_ne!(runs.len(), 0);
        assert!(
            runs.iter()
                .all(|(range, _)| range.start >= 2 && range.end <= 8)
        );
        let middle = runs
            .iter()
            .find(|(range, _)| range.start == 5)
            .and_then(|(_, style)| style.color)
            .expect("the middle is lit");
        assert!(middle.l > 0.5, "{middle:?}");
        assert_eq!(runs_at("Turning on", ink, canvas, 0.).len(), 0);
    }

    #[test]
    fn the_code_part_is_a_run_of_its_own() {
        // Given a code range
        let ranges = |highlights: Vec<(Range<usize>, HighlightStyle)>| {
            highlights
                .into_iter()
                .map(|(range, _)| range)
                .collect::<Vec<_>>()
        };

        // When / Then it's a run, split where a lit one crosses it
        assert_eq!(ranges(split_at(Vec::new(), Some(7..21))), vec![7..21]);
        // A lit character across the boundary splits there.
        let lit = vec![(6..9, HighlightStyle::color(gpui::red()))];
        assert_eq!(ranges(split_at(lit, Some(7..21))), vec![6..7, 7..9, 9..21]);
        assert_eq!(
            ranges(split_at(Vec::new(), None)),
            Vec::<Range<usize>>::new()
        );
    }
}
