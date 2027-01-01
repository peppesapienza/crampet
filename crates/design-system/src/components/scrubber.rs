//! A playhead on a timeline with its moments marked, as a session replay's scrubber (#136): plain
//! fractions and tones in, and a click or a drag seeks.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, ElementId, HitboxBehavior, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Window, canvas, point, px, quad, size,
};

use crate::{ActiveTheme, StatusTone, Theme};

/// A moment on the timeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrubberMark {
    /// Where it is, from 0 (the start) to 1 (the end).
    pub at: f32,
    pub tone: StatusTone,
    /// Drawn taller, as a flow's start and end are beside its steps.
    pub is_major: bool,
}

type SeekHandler = Rc<dyn Fn(f32, &mut Window, &mut App) + 'static>;

const HEIGHT: Pixels = px(24.);
const TRACK: Pixels = px(4.);
const MARK_WIDTH: Pixels = px(2.);
const MARK: Pixels = px(10.);
const MAJOR_MARK: Pixels = px(16.);
const KNOB: Pixels = px(10.);

#[derive(IntoElement)]
pub struct Scrubber {
    id: ElementId,
    position: f32,
    marks: Vec<ScrubberMark>,
    on_seek: Option<SeekHandler>,
}

impl std::fmt::Debug for Scrubber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scrubber")
            .field("position", &self.position)
            .field("marks", &self.marks)
            .finish_non_exhaustive()
    }
}

impl Scrubber {
    /// `position` from 0 to 1; `id` keeps a drag across frames.
    pub fn new(id: impl Into<ElementId>, position: f32, marks: Vec<ScrubberMark>) -> Self {
        Self {
            id: id.into(),
            position,
            marks,
            on_seek: None,
        }
    }

    /// Called with the fraction a click or a drag points at.
    #[must_use]
    pub fn on_seek(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_seek = Some(Rc::new(handler));
        self
    }
}

/// The fraction of `bounds`' width `x` is at, within 0 and 1.
fn fraction(x: Pixels, bounds: Bounds<Pixels>) -> f32 {
    let width = f32::from(bounds.size.width);
    if width <= 0. {
        return 0.;
    }
    (f32::from(x - bounds.origin.x) / width).clamp(0., 1.)
}

impl RenderOnce for Scrubber {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            position,
            marks,
            on_seek,
        } = self;
        // Only a press on the bar starts a drag: one that began on a button or in text doesn't.
        let dragging = window.use_keyed_state(id, cx, |_, _| false);
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                paint(position, &marks, bounds, cx.theme(), window);
                let Some(on_seek) = on_seek else { return };
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                let (seek, pressed) = (Rc::clone(&on_seek), dragging.clone());
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        pressed.write(cx, true);
                        seek(fraction(event.position.x, bounds), window, cx);
                    }
                });
                let moved = dragging.clone();
                // On the window, so a drag goes on past the bar's ends.
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && *moved.read(cx) {
                        on_seek(fraction(event.position.x, bounds), window, cx);
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                    if *dragging.read(cx) {
                        dragging.write(cx, false);
                    }
                });
            },
        )
        .w_full()
        .h(HEIGHT)
    }
}

fn paint(
    position: f32,
    marks: &[ScrubberMark],
    bounds: Bounds<Pixels>,
    theme: Theme,
    window: &mut Window,
) {
    let middle = bounds.origin.y + bounds.size.height / 2.;
    let x_at = |at: f32| bounds.origin.x + bounds.size.width * at.clamp(0., 1.);
    let bar = |from: Pixels, to: Pixels, height: Pixels, color: Hsla| {
        quad(
            Bounds::new(
                point(from, middle - height / 2.),
                size((to - from).max(px(0.)), height),
            ),
            height / 2.,
            color,
            px(0.),
            gpui::transparent_black(),
            gpui::BorderStyle::Solid,
        )
    };
    let start = bounds.origin.x;
    let end = start + bounds.size.width;
    window.paint_quad(bar(start, end, TRACK, theme.raised()));
    window.paint_quad(bar(start, x_at(position), TRACK, theme.ink_subtle()));
    // Failures last, so one isn't hidden under a step at the same moment.
    let mut ordered: Vec<&ScrubberMark> = marks.iter().collect();
    ordered.sort_by_key(|mark| match mark.tone {
        StatusTone::Fail => 2,
        StatusTone::Attention => 1,
        _ => 0,
    });
    for mark in ordered {
        let height = if mark.is_major { MAJOR_MARK } else { MARK };
        let x = x_at(mark.at) - MARK_WIDTH / 2.;
        window.paint_quad(quad(
            Bounds::new(point(x, middle - height / 2.), size(MARK_WIDTH, height)),
            px(1.),
            mark.tone.color(&theme),
            px(0.),
            gpui::transparent_black(),
            gpui::BorderStyle::Solid,
        ));
    }
    let knob = x_at(position);
    window.paint_quad(quad(
        Bounds::new(
            point(knob - KNOB / 2., middle - KNOB / 2.),
            size(KNOB, KNOB),
        ),
        KNOB / 2.,
        theme.ink(),
        px(1.),
        theme.canvas(),
        gpui::BorderStyle::Solid,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_its_share_of_the_width_within_the_ends() {
        // Given a track 200 wide
        let bounds = Bounds::new(point(px(100.), px(0.)), size(px(200.), px(24.)));

        // When / Then a point is its share, clamped to the ends
        assert!((fraction(px(150.), bounds) - 0.25).abs() < f32::EPSILON);
        assert!(fraction(px(50.), bounds).abs() < f32::EPSILON);
        assert!((fraction(px(400.), bounds) - 1.).abs() < f32::EPSILON);

        // Given a track with no width
        let empty = Bounds::new(point(px(0.), px(0.)), size(px(0.), px(24.)));

        // When / Then the share is zero
        assert!(fraction(px(10.), empty).abs() < f32::EPSILON);
    }
}
