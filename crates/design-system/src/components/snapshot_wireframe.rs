//! A device's screen drawn as the frames of its elements, from a
//! snapshot rather than a picture: what a step saw, with the element it matched filled and the
//! ones nearest to a miss dashed. It takes plain rects, so it knows nothing of snapshots.
//!
//! The geometry (scale, which label shows, which is covered) is plain code with its own tests;
//! [`SnapshotWireframe`] only paints it.

use gpui::prelude::*;
use gpui::{
    App, BorderStyle, Bounds, ContentMask, Font, Hsla, Pixels, SharedString, Size, TextAlign,
    TextRun, Window, canvas, point, px, quad, size,
};

use crate::components::device_frame::{self, CORNER_RADIUS_SHARE};
use crate::tokens::{Typeface, wash};
use crate::{ActiveTheme, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Emphasis {
    #[default]
    Plain,
    /// What the step's selector found.
    Matched,
    /// Close to what a failed step looked for.
    Nearest,
}

/// A rect in points, origin top-left.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn max_x(self) -> f32 {
        self.x + self.width
    }

    pub fn max_y(self) -> f32 {
        self.y + self.height
    }

    pub fn mid_y(self) -> f32 {
        self.y + self.height / 2.
    }

    pub fn area(self) -> f32 {
        self.width * self.height
    }

    fn scaled(self, scale: f32) -> Self {
        Self::new(
            self.x * scale,
            self.y * scale,
            self.width * scale,
            self.height * scale,
        )
    }

    /// `CGRect.intersects`: rects that only share an edge don't.
    pub fn intersects(self, other: Self) -> bool {
        self.x < other.max_x()
            && other.x < self.max_x()
            && self.y < other.max_y()
            && other.y < self.max_y()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WireframeBox {
    pub id: SharedString,
    /// In the screen's points, origin top-left.
    pub frame: Rect,
    pub label: Option<SharedString>,
    /// What it shows when `label` doesn't fit (`"Continue"` for `button "Continue"`).
    pub short_label: Option<SharedString>,
    pub emphasis: Emphasis,
    /// A surface drawn over the app (an alert), filled so what's under it recedes.
    pub is_surface: bool,
}

impl WireframeBox {
    pub fn new(id: impl Into<SharedString>, frame: Rect, label: Option<&str>) -> Self {
        Self {
            id: id.into(),
            frame,
            label: label.map(|label| SharedString::from(label.to_owned())),
            short_label: None,
            emphasis: Emphasis::Plain,
            is_surface: false,
        }
    }

    #[must_use]
    pub fn short_label(mut self, label: &str) -> Self {
        self.short_label = Some(SharedString::from(label.to_owned()));
        self
    }

    #[must_use]
    pub fn emphasis(mut self, emphasis: Emphasis) -> Self {
        self.emphasis = emphasis;
        self
    }

    #[must_use]
    pub fn surface(mut self) -> Self {
        self.is_surface = true;
        self
    }
}

/// Below this height on screen a label wouldn't read.
pub const LABEL_HEIGHT: f32 = 9.;
pub const LABEL_INSET: f32 = 4.;
const LABEL_SIZE: Pixels = px(8.);
const BOX_RADIUS: Pixels = px(3.);
const EMPHASIS_STROKE: Pixels = px(1.5);

/// How much the screen shrinks to fit `size`.
pub fn scale(screen: Size<f32>, size: Size<f32>) -> f32 {
    (size.width / screen.width).min(size.height / screen.height)
}

/// Where a label `measured` big sits in `rect`: inset from its leading edge, centred vertically.
pub fn label_line(rect: Rect, measured: Size<f32>) -> Rect {
    Rect::new(
        rect.x + LABEL_INSET,
        rect.mid_y() - measured.height / 2.,
        measured.width,
        measured.height,
    )
}

/// The first of a box's labels that fits inside it.
pub fn fitting_label(rect: Rect, lines: &[Rect]) -> Option<usize> {
    lines
        .iter()
        .position(|line| line.max_x() <= rect.max_x() - LABEL_INSET)
}

/// A label cut short, or one over a smaller box (a bar's title over its buttons, a container's
/// over its fields), reads as noise: the tree beside it names them all. Of two boxes the same size
/// (a cell and its button), the one drawn later keeps its label.
#[expect(
    clippy::float_cmp,
    reason = "equal areas only come from boxes with the same frame, so exact equality is the test meant"
)]
pub fn label_is_covered(index: usize, rects: &[Rect], line: Rect) -> bool {
    let area = rects[index].area();
    rects.iter().enumerate().any(|(other, rect)| {
        other != index
            && rect.intersects(line)
            && (rect.area() < area || (rect.area() == area && other > index))
    })
}

/// The canvas keeps the screen's aspect ratio at the width the caller gives, as a
/// [`DeviceFrame`](crate::DeviceFrame) does.
#[derive(Debug, Clone, IntoElement)]
pub struct SnapshotWireframe {
    screen: Size<f32>,
    boxes: Vec<WireframeBox>,
    width: Pixels,
}

impl SnapshotWireframe {
    /// `boxes` back to front: a later one draws over an earlier one.
    pub fn new(screen: Size<f32>, boxes: Vec<WireframeBox>, width: Pixels) -> Self {
        Self {
            screen,
            boxes,
            width,
        }
    }
}

impl RenderOnce for SnapshotWireframe {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let ratio = device_frame::aspect_ratio(Some(self.screen));
        let height = self.width / ratio;
        let Self { screen, boxes, .. } = self;
        canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| paint(screen, &boxes, bounds, window, cx),
        )
        .flex_none()
        .w(self.width)
        .h(height)
    }
}

fn paint(
    screen: Size<f32>,
    boxes: &[WireframeBox],
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    if screen.width <= 0. || screen.height <= 0. {
        return;
    }
    let theme = cx.theme();
    let canvas_size = size(f32::from(bounds.size.width), f32::from(bounds.size.height));
    let scale = scale(screen, canvas_size);
    let glass_radius = bounds.size.width * CORNER_RADIUS_SHARE;
    window.paint_quad(quad(
        bounds,
        glass_radius,
        theme.canvas(),
        px(0.),
        theme.hairline_strong(),
        BorderStyle::Solid,
    ));
    let rects: Vec<Rect> = boxes.iter().map(|b| b.frame.scaled(scale)).collect();
    // GPUI's content masks are rectangles, so boxes clip to the screen's bounds rather than to
    // its rounded glass; the glass's stroke, drawn last, covers most of the corners.
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        for (index, wireframe_box) in boxes.iter().enumerate() {
            let rect = rects[index];
            if rect.width < 1. || rect.height < 1. {
                continue;
            }
            paint_box(wireframe_box, rect, bounds, theme, window);
            if rect.height < LABEL_HEIGHT {
                continue;
            }
            paint_label(wireframe_box, index, &rects, bounds, theme, window, cx);
        }
    });
    window.paint_quad(quad(
        bounds,
        glass_radius,
        gpui::transparent_black(),
        EMPHASIS_STROKE,
        theme.hairline_strong(),
        BorderStyle::Solid,
    ));
}

fn on_screen(rect: Rect, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        point(bounds.origin.x + px(rect.x), bounds.origin.y + px(rect.y)),
        size(px(rect.width), px(rect.height)),
    )
}

fn paint_box(
    wireframe_box: &WireframeBox,
    rect: Rect,
    bounds: Bounds<Pixels>,
    theme: Theme,
    window: &mut Window,
) {
    let clear = gpui::transparent_black();
    let base: Hsla = if wireframe_box.is_surface {
        theme.surface()
    } else {
        clear
    };
    // The dash pattern is GPUI's own.
    let (fill, stroke, width, style) = match wireframe_box.emphasis {
        Emphasis::Plain => (clear, theme.hairline_strong(), px(1.), BorderStyle::Solid),
        Emphasis::Matched => (
            wash(theme.glacier()),
            theme.glacier(),
            EMPHASIS_STROKE,
            BorderStyle::Solid,
        ),
        Emphasis::Nearest => (
            wash(theme.attention()),
            theme.attention(),
            EMPHASIS_STROKE,
            BorderStyle::Dashed,
        ),
    };
    let bounds = on_screen(rect, bounds);
    if wireframe_box.is_surface {
        window.paint_quad(quad(
            bounds,
            BOX_RADIUS,
            base,
            px(0.),
            clear,
            BorderStyle::Solid,
        ));
    }
    window.paint_quad(quad(bounds, BOX_RADIUS, fill, width, stroke, style));
}

fn paint_label(
    wireframe_box: &WireframeBox,
    index: usize,
    rects: &[Rect],
    bounds: Bounds<Pixels>,
    theme: Theme,
    window: &mut Window,
    cx: &mut App,
) {
    let rect = rects[index];
    let color = if wireframe_box.emphasis == Emphasis::Plain {
        theme.ink_muted()
    } else {
        theme.ink()
    };
    let font = Font {
        family: Typeface::Mono.family().into(),
        ..Font::default()
    };
    let shaped: Vec<_> = [&wireframe_box.label, &wireframe_box.short_label]
        .into_iter()
        .flatten()
        .map(|label| {
            let run = TextRun {
                len: label.len(),
                font: font.clone(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window
                .text_system()
                .shape_line(label.clone(), LABEL_SIZE, &[run], None);
            let height = f32::from(line.ascent + line.descent);
            let measured = size(f32::from(line.width), height);
            (line, label_line(rect, measured))
        })
        .collect();
    let lines: Vec<Rect> = shaped.iter().map(|(_, line)| *line).collect();
    let Some(chosen) = fitting_label(rect, &lines) else {
        return;
    };
    let (text, line) = &shaped[chosen];
    if label_is_covered(index, rects, *line) {
        return;
    }
    let origin = on_screen(*line, bounds).origin;
    // A label that can't paint (no glyphs headless) leaves its box unlabelled; nothing to recover.
    let _ = text.paint(origin, px(line.height), TextAlign::Left, None, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rects_sharing_an_edge_dont_intersect() {
        // Given a square
        let a = Rect::new(0., 0., 10., 10.);

        // When / Then touching isn't intersecting, overlapping is
        assert!(!a.intersects(Rect::new(10., 0., 5., 5.)));
        assert!(a.intersects(Rect::new(9.5, 0., 5., 5.)));
        assert!(a.intersects(Rect::new(2., 2., 0., 3.)));
    }

    #[test]
    fn scales_to_the_tighter_side() {
        // When / Then the screen fits by whichever side is tighter
        assert_eq!(scale(size(400., 800.), size(200., 200.)), 0.25);
        assert_eq!(scale(size(400., 800.), size(100., 800.)), 0.25);
    }

    #[test]
    fn picks_the_first_label_that_fits() {
        // Given a box with a long and a short label
        let rect = Rect::new(0., 0., 60., 20.);
        let long = label_line(rect, size(80., 10.));
        let short = label_line(rect, size(40., 10.));

        // When / Then the first that fits is picked, if any
        assert_eq!(short, Rect::new(4., 5., 40., 10.));
        assert_eq!(fitting_label(rect, &[long, short]), Some(1));
        assert_eq!(fitting_label(rect, &[long]), None);
    }

    #[test]
    fn a_smaller_box_or_a_later_twin_covers_a_label() {
        // Given a bar holding a button
        let bar = Rect::new(0., 0., 100., 40.);
        let button = Rect::new(50., 10., 20., 20.);
        let line = label_line(bar, size(60., 10.));

        // When / Then the smaller box covers the bar's label, not the reverse
        assert!(label_is_covered(0, &[bar, button], line));
        assert!(!label_is_covered(
            1,
            &[bar, button],
            label_line(button, size(10., 10.))
        ));

        // Given two equal boxes
        let twin = bar;

        // When / Then the later one covers the earlier
        assert!(label_is_covered(0, &[bar, twin], line));
        assert!(!label_is_covered(1, &[bar, twin], line));
    }
}
