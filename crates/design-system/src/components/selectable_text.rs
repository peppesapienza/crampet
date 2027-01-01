//! `.textSelection(.enabled)`: text the person can select by dragging, take a word or a paragraph
//! of with two or three clicks, and copy. Never give it a secret's value (boundary 7).
//!
//! It lays out and draws as the text alone would: it takes the style around it, and wraps,
//! truncates and aligns as its parent says. Its selection is a [`TextBuffer`], as a text input's.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, DispatchPhase, ElementId, Entity,
    FocusHandle, GlobalElementId, HighlightStyle, Hitbox, HitboxBehavior, InspectorElementId,
    KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    SharedString, StyledText, TextAlign, TextLayout, Window, combine_highlights, div, point,
};

use crate::text_input::{Copy, SelectAll, SelectionUnit, TextBuffer};
use crate::{ActiveTheme, Typeface};

const KEY_CONTEXT: &str = "SelectableText";

pub(crate) fn bind_keys(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-a", SelectAll, context),
        KeyBinding::new("cmd-c", Copy, context),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-a", SelectAll, context),
        KeyBinding::new("ctrl-c", Copy, context),
    ]);
}

/// `SelectableText::new("error", message)`. The id keeps the selection across frames, so it has to
/// be unique among its siblings.
#[derive(IntoElement)]
pub struct SelectableText {
    id: ElementId,
    text: SharedString,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    code: Option<Range<usize>>,
}

impl std::fmt::Debug for SelectableText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelectableText")
            .field("id", &self.id)
            .field("text", &self.text)
            .finish_non_exhaustive()
    }
}

impl SelectableText {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            highlights: Vec::new(),
            code: None,
        }
    }

    /// The bytes of the text in the code face, such as the element a trace line names.
    #[must_use]
    pub fn code(mut self, range: Option<Range<usize>>) -> Self {
        self.code = range;
        self
    }

    /// Ranges styled apart from the rest, such as a log line's level: byte ranges of the text,
    /// in order and not overlapping.
    #[must_use]
    pub fn highlights(mut self, highlights: Vec<(Range<usize>, HighlightStyle)>) -> Self {
        self.highlights = highlights;
        self
    }
}

/// What one text keeps between frames.
struct Selection {
    buffer: TextBuffer,
    focus: FocusHandle,
    /// While the button is down: what the first click took, and by what the drag extends it.
    drag: Option<(Range<usize>, SelectionUnit)>,
}

impl Selection {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            buffer: TextBuffer::new(true),
            focus: cx.focus_handle(),
            drag: None,
        }
    }

    /// Follows the text shown. A selection survives text added after it, as a log's new lines.
    fn show(&mut self, text: &str) {
        if self.buffer.text() == text {
            return;
        }
        let kept = text
            .starts_with(self.buffer.text())
            .then(|| self.buffer.selected_range());
        self.buffer.set_text(text);
        let range = kept.unwrap_or(0..0);
        self.buffer.move_to(range.start);
        self.buffer.select_to(range.end);
    }

    fn press(&mut self, offset: usize, clicks: usize, extends: bool) {
        let unit = SelectionUnit::of_clicks(clicks);
        let anchor = if extends {
            // Shift-click keeps the end the selection started from.
            let selected = self.buffer.selected_range();
            let fixed = if self.buffer.is_reversed() {
                selected.end
            } else {
                selected.start
            };
            fixed..fixed
        } else {
            self.buffer.unit_at(offset, unit)
        };
        self.buffer
            .select_span(&anchor, &self.buffer.unit_at(offset, unit));
        self.drag = Some((anchor, unit));
    }

    fn drag_to(&mut self, offset: usize) {
        if let Some((anchor, unit)) = self.drag.clone() {
            self.buffer
                .select_span(&anchor, &self.buffer.unit_at(offset, unit));
        }
    }
}

impl RenderOnce for SelectableText {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = ElementId::NamedChild(self.id.clone().into(), "selection".into());
        let state = window.use_keyed_state(key, cx, |_, cx| Selection::new(cx));
        state.update(cx, |selection, _| selection.show(&self.text));
        let selection = state.read(cx);
        let focus = selection.focus.clone();
        let text: SharedString = selection.buffer.text().to_owned().into();
        let selected = Some(selection.buffer.selected_range())
            .filter(|range| !range.is_empty() && focus.is_focused(window))
            .map(|range| {
                let mut background = cx.theme().glacier();
                background.a = 0.25;
                (
                    range,
                    HighlightStyle {
                        background_color: Some(background),
                        ..HighlightStyle::default()
                    },
                )
            });
        let highlights: Vec<_> = combine_highlights(self.highlights, selected).collect();
        // GPUI changes a run's face only when the whole run is inside the range, so the code
        // part needs a run boundary at each end.
        let bounds = self
            .code
            .clone()
            .map(|range| (range, HighlightStyle::default()));
        let highlights: Vec<_> = combine_highlights(highlights, bounds).collect();
        let families: Vec<(Range<usize>, SharedString)> = self
            .code
            .map(|range| (range, Typeface::Mono.family().into()))
            .into_iter()
            .collect();
        let copy = state.clone();
        let select_all = state.clone();
        div()
            .id(self.id)
            .min_w_0()
            .key_context(KEY_CONTEXT)
            .track_focus(&focus)
            .on_action(move |_: &Copy, _, cx| {
                if let Some(text) = copy.read(cx).buffer.copy() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            })
            .on_action(move |_: &SelectAll, _, cx| {
                select_all.update(cx, |selection, cx| {
                    selection.buffer.select_all();
                    cx.notify();
                });
            })
            .child(Body {
                state,
                text: StyledText::new(text.clone())
                    .with_font_family_overrides(families)
                    .with_highlights(highlights),
                source: text,
            })
    }
}

/// The text itself, with the mouse over it.
struct Body {
    state: Entity<Selection>,
    text: StyledText,
    source: SharedString,
}

impl Element for Body {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.text.request_layout(None, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.text
            .prepaint(None, inspector, bounds, state, window, cx);
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout_state: &mut Self::RequestLayoutState,
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.text
            .paint(None, inspector, bounds, layout_state, &mut (), window, cx);
        window.set_cursor_style(CursorStyle::IBeam, hitbox);
        let align = window.text_style().text_align;

        let (state, layout, source) = (
            self.state.clone(),
            self.text.layout().clone(),
            self.source.clone(),
        );
        let pressed = hitbox.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                return;
            }
            if pressed.is_hovered(window) {
                let offset = offset_at(&layout, &source, event.position, align);
                state.update(cx, |selection, cx| {
                    selection.press(offset, event.click_count, event.modifiers.shift);
                    cx.notify();
                });
            } else if !state.read(cx).buffer.selected_range().is_empty() {
                // A click elsewhere deselects, whether or not what's there takes the focus.
                state.update(cx, |selection, cx| {
                    selection.buffer.move_to(0);
                    cx.notify();
                });
            }
        });

        let (state, layout, source) = (
            self.state.clone(),
            self.text.layout().clone(),
            self.source.clone(),
        );
        // On the window rather than the hitbox, so a drag goes on past the text's edges.
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble && state.read(cx).drag.is_some() {
                let offset = offset_at(&layout, &source, event.position, align);
                state.update(cx, |selection, cx| {
                    selection.drag_to(offset);
                    cx.notify();
                });
            }
        });

        let state = self.state.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
            if state.read(cx).drag.is_some() {
                state.update(cx, |selection, _| selection.drag = None);
            }
        });
    }
}

/// The offset in `source` nearest to `position`: its start above the text, its end below.
#[expect(clippy::cast_precision_loss, reason = "a text's rows")]
fn offset_at(
    layout: &TextLayout,
    source: &str,
    position: Point<Pixels>,
    align: TextAlign,
) -> usize {
    let bounds = layout.bounds();
    let line_height = layout.line_height();
    if position.y < bounds.top() {
        return 0;
    }
    let mut top = bounds.top();
    let mut start = 0;
    for line in layout.line_layouts() {
        let rows = line.wrap_boundaries.len() + 1;
        let bottom = top + line_height * rows as f32;
        if position.y >= bottom {
            top = bottom;
            start += line.unwrapped_layout.len + 1;
            continue;
        }
        let row = (0..rows)
            .find(|row| position.y < top + line_height * (*row + 1) as f32)
            .unwrap_or(rows - 1);
        let x_at = |boundary: usize| {
            let boundary = line.wrap_boundaries[boundary];
            line.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix]
                .position
                .x
        };
        let row_start = if row == 0 {
            Pixels::ZERO
        } else {
            x_at(row - 1)
        };
        let row_end = if row + 1 == rows {
            line.unwrapped_layout.width
        } else {
            x_at(row)
        };
        let spare = bounds.size.width - (row_end - row_start);
        let indent = match align {
            TextAlign::Left => Pixels::ZERO,
            TextAlign::Center => spare / 2.,
            TextAlign::Right => spare,
        };
        let local = point(
            position.x - bounds.left() - indent,
            line_height * (row as f32 + 0.5),
        );
        let found = start
            + line
                .closest_index_for_position(local, line_height)
                .unwrap_or_else(|index| index);
        return in_source(&layout.text(), source, found);
    }
    source.len()
}

/// Where an offset in the text as drawn is in `source`. They differ when it's truncated: the
/// ellipsis stands for all the text on its side that was cut.
fn in_source(drawn: &str, source: &str, offset: usize) -> usize {
    if drawn == source {
        return offset.min(source.len());
    }
    if let Some(end) = drawn.strip_prefix('…')
        && source.ends_with(end)
    {
        let ellipsis = drawn.len() - end.len();
        return if offset < ellipsis {
            0
        } else {
            source.len() - drawn.len().saturating_sub(offset)
        };
    }
    let same = drawn
        .char_indices()
        .zip(source.chars())
        .find(|((_, a), b)| a != b)
        .map_or_else(|| drawn.len().min(source.len()), |((index, _), _)| index);
    if offset > same { source.len() } else { offset }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_offset_in_truncated_text_maps_to_the_source_taking_what_the_ellipsis_hides() {
        // Given offsets in what's shown, whose ellipsis is three bytes
        for (shown, source, offset, expected) in [
            ("abc", "abc", 2, 2),
            ("abc", "abc", 9, 3),
            ("abc…", "abcdefgh", 2, 2),
            ("abc…", "abcdefgh", 3, 3),
            ("abc…", "abcdefgh", 6, 8),
            ("…fgh", "abcdefgh", 0, 0),
            ("…fgh", "abcdefgh", 3, 5),
            ("…fgh", "abcdefgh", 4, 6),
            ("…fgh", "abcdefgh", 6, 8),
        ] {
            // When / Then it's that offset of the source
            assert_eq!(
                in_source(shown, source, offset),
                expected,
                "{shown} at {offset}"
            );
        }
    }
}
