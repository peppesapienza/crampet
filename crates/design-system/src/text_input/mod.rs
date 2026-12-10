// The entity, its actions and the element that shapes and paints the text are adapted from Zed's
// `crates/gpui/examples/input.rs` (rev 1a851b9); wrapping, the line range, scrolling, up and down,
// submitting and the chrome are Crampet's.
//
// Copyright 2022 - 2025 Zed Industries, Inc.
//
// Licensed under the Apache License, Version 2.0 (the "License"); you may not use this file
// except in compliance with the License. You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software distributed under the
// License is distributed on an "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND,
// either express or implied. See the License for the specific language governing permissions and
// limitations under the License.

//! A text input (#310): Swift's `TextField`, which GPUI doesn't have (D76). One or more lines,
//! typing and the IME through [`EntityInputHandler`], the keys [`bind_keys`] binds, the clipboard,
//! a placeholder and focus. Its editing logic is [`TextBuffer`], tested without a window.
//!
//! It draws in the `TextField` style (`CrampetTextFieldStyle.swift`), or plain inside chrome of
//! its caller's, as the feed's composer is (`.textFieldStyle(.plain)`).

mod buffer;
mod layout;

use std::ops::{Range, RangeInclusive};

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla,
    KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    Pixels, Point, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, actions,
    div, fill, point, px, relative, size,
};

pub use buffer::TextBuffer;
pub use layout::InputLayout;

use crate::styles::button::DISABLED_OPACITY;
use crate::styles::text_field::{FIELD_HEIGHT, focus_outline};
use crate::tokens::{Radius, Space, TextStyle, TypeStyled};
use crate::{ActiveTheme, Theme};

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        Paste,
        Cut,
        Copy,
        Submit,
        Newline,
        ShowCharacterPalette,
    ]
);

/// The key context the bindings apply in.
pub const KEY_CONTEXT: &str = "TextInput";

/// Binds the input's keys, once per app: the clipboard and Select All on ⌘ on macOS and on Ctrl
/// elsewhere.
pub fn bind_keys(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("shift-backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("shift-home", SelectHome, context),
        KeyBinding::new("shift-end", SelectEnd, context),
        KeyBinding::new("enter", Submit, context),
        KeyBinding::new("shift-enter", Newline, context),
        KeyBinding::new("alt-enter", Newline, context),
    ]);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-a", SelectAll, context),
        KeyBinding::new("cmd-v", Paste, context),
        KeyBinding::new("cmd-c", Copy, context),
        KeyBinding::new("cmd-x", Cut, context),
        KeyBinding::new("cmd-left", Home, context),
        KeyBinding::new("cmd-right", End, context),
        KeyBinding::new("cmd-shift-left", SelectHome, context),
        KeyBinding::new("cmd-shift-right", SelectEnd, context),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, context),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-a", SelectAll, context),
        KeyBinding::new("ctrl-v", Paste, context),
        KeyBinding::new("ctrl-c", Copy, context),
        KeyBinding::new("ctrl-x", Cut, context),
    ]);
}

/// What the input tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextInputEvent {
    /// The text changed: typed, deleted, pasted or composed.
    Changed,
    /// Return, as Swift's `.onSubmit`.
    Submitted,
}

/// How the input draws around its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextInputChrome {
    /// `CrampetTextFieldStyle`: canvas, a hairline, the focus ring.
    #[default]
    Field,
    /// The text alone, for a caller that draws the chrome (the feed's composer).
    Plain,
}

/// A text input: `cx.new(|cx| TextInput::new(cx).placeholder("Search flows"))`.
pub struct TextInput {
    focus_handle: FocusHandle,
    buffer: TextBuffer,
    placeholder: SharedString,
    /// How many lines it shows, growing with its text; past the last it scrolls.
    lines: RangeInclusive<usize>,
    style: TextStyle,
    chrome: TextInputChrome,
    enabled: bool,
    /// The last frame's layout and where it was painted, for the mouse, the IME and up and down.
    last: Option<(InputLayout, Bounds<Pixels>)>,
    /// How far the text is scrolled: down in several lines, right in one.
    scroll: Point<Pixels>,
    is_selecting: bool,
}

impl std::fmt::Debug for TextInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextInput")
            .field("buffer", &self.buffer)
            .field("placeholder", &self.placeholder)
            .field("lines", &self.lines)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl TextInput {
    /// A single-line input in the field style.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            buffer: TextBuffer::new(false),
            placeholder: SharedString::default(),
            lines: 1..=1,
            style: TextStyle::Body,
            chrome: TextInputChrome::Field,
            enabled: true,
            last: None,
            scroll: Point::default(),
            is_selecting: false,
        }
    }

    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Several lines, wrapping: it shows `lines.start()` at least and `lines.end()` at most, as
    /// Swift's `.lineLimit(1...6)` on a vertical field. Return still submits; Shift-Return and
    /// Option-Return break the line.
    #[must_use]
    pub fn multi_line(mut self, lines: RangeInclusive<usize>) -> Self {
        let text = self.buffer.text().to_owned();
        self.buffer = TextBuffer::new(true);
        self.buffer.set_text(&text);
        let start = (*lines.start()).max(1);
        self.lines = start..=(*lines.end()).max(start);
        self
    }

    #[must_use]
    pub fn chrome(mut self, chrome: TextInputChrome) -> Self {
        self.chrome = chrome;
        self
    }

    #[must_use]
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }

    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    pub fn buffer(&self) -> &TextBuffer {
        &self.buffer
    }

    /// Where the text was last painted; `None` before the first frame.
    pub fn painted_bounds(&self) -> Option<Bounds<Pixels>> {
        self.last.as_ref().map(|(_, bounds)| *bounds)
    }

    pub fn lines(&self) -> RangeInclusive<usize> {
        self.lines.clone()
    }

    /// Replaces the text, as an owner that clears the field after sending does.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.buffer.set_text(text);
        self.scroll = Point::default();
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// A disabled input draws faded and takes no input.
    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.enabled = enabled;
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    /// Applies `edit` to the buffer, then tells the platform and the owner what changed.
    fn edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut TextBuffer),
    ) {
        if !self.enabled {
            return;
        }
        let before = self.buffer.text().len();
        let text = self.buffer.text().to_owned();
        edit(&mut self.buffer);
        let changed = before != self.buffer.text().len() || text != self.buffer.text();
        window.notify_text_input_changed(&self.focus_handle);
        if changed {
            cx.emit(TextInputEvent::Changed);
        }
        cx.notify();
    }

    /// Moves the caret or the selection, without changing the text.
    fn select(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut TextBuffer),
    ) {
        change(&mut self.buffer);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        let mut deleted = true;
        self.edit(window, cx, |buffer| deleted = buffer.backspace());
        if !deleted {
            window.play_system_bell();
        }
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        let mut deleted = true;
        self.edit(window, cx, |buffer| deleted = buffer.delete());
        if !deleted {
            window.play_system_bell();
        }
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        self.select(window, cx, TextBuffer::move_left);
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        self.select(window, cx, TextBuffer::move_right);
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(-1);
        self.select(window, cx, |buffer| buffer.move_to(target));
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(1);
        self.select(window, cx, |buffer| buffer.move_to(target));
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select(window, cx, TextBuffer::select_left);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select(window, cx, TextBuffer::select_right);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(-1);
        self.select(window, cx, |buffer| buffer.select_to(target));
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(1);
        self.select(window, cx, |buffer| buffer.select_to(target));
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.select(window, cx, TextBuffer::select_all);
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.select(window, cx, |buffer| buffer.move_to(buffer.line_start()));
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.select(window, cx, |buffer| buffer.move_to(buffer.line_end()));
    }

    fn select_home(&mut self, _: &SelectHome, window: &mut Window, cx: &mut Context<Self>) {
        self.select(window, cx, |buffer| buffer.select_to(buffer.line_start()));
    }

    fn select_end(&mut self, _: &SelectEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select(window, cx, |buffer| buffer.select_to(buffer.line_end()));
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.edit(window, cx, |buffer| buffer.paste(&text));
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.buffer.copy() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        let mut cut = None;
        self.edit(window, cx, |buffer| cut = buffer.cut());
        if let Some(text) = cut {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        if self.enabled {
            cx.emit(TextInputEvent::Submitted);
        }
    }

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.is_multi_line() {
            self.edit(window, cx, |buffer| {
                buffer.newline();
            });
        } else {
            // A single line has no breaks: Return's job.
            self.submit(&Submit, window, cx);
        }
    }

    #[allow(clippy::unused_self, reason = "an action listener's signature")]
    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    /// Where up (`-1`) or down (`1`) takes the caret: the same x a line away. Past the first or
    /// last line, or in a single line, it goes to the text's start or end, as macOS fields do.
    fn vertical_target(&self, direction: i8) -> usize {
        let to_edge = if direction < 0 {
            0
        } else {
            self.buffer.text().len()
        };
        let Some((layout, _)) = self.last.as_ref() else {
            return to_edge;
        };
        if !self.buffer.is_multi_line() || layout.text() != self.buffer.text() {
            return to_edge;
        }
        layout
            .vertical_neighbour(self.buffer.cursor(), direction)
            .unwrap_or(to_edge)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.enabled {
            return;
        }
        self.is_selecting = true;
        window.focus(&self.focus_handle, cx);
        let offset = self.offset_for_mouse(event.position);
        if event.modifiers.shift {
            self.select(window, cx, |buffer| buffer.select_to(offset));
        } else {
            self.select(window, cx, |buffer| buffer.move_to(offset));
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            let offset = self.offset_for_mouse(event.position);
            self.select(window, cx, |buffer| buffer.select_to(offset));
        }
    }

    fn offset_for_mouse(&self, position: Point<Pixels>) -> usize {
        match &self.last {
            Some((layout, bounds)) if layout.text() == self.buffer.text() => {
                layout.offset_for(position - bounds.origin + self.scroll)
            }
            _ => 0,
        }
    }

    /// Scrolls so the caret is in view of a `viewport` that big.
    fn scroll_to_caret(
        &mut self,
        caret: Point<Pixels>,
        viewport: gpui::Size<Pixels>,
        line: Pixels,
    ) {
        if self.buffer.is_multi_line() {
            self.scroll.x = Pixels::ZERO;
            if caret.y < self.scroll.y {
                self.scroll.y = caret.y;
            } else if caret.y + line > self.scroll.y + viewport.height {
                self.scroll.y = caret.y + line - viewport.height;
            }
        } else {
            self.scroll.y = Pixels::ZERO;
            let caret_width = CARET_WIDTH;
            if caret.x < self.scroll.x {
                self.scroll.x = caret.x;
            } else if caret.x + caret_width > self.scroll.x + viewport.width {
                self.scroll.x = caret.x + caret_width - viewport.width;
            }
        }
    }
}

const CARET_WIDTH: Pixels = px(1.5);

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let focused = self.enabled && self.focus_handle.is_focused(window);
        let text = div()
            .w_full()
            .text_style(self.style)
            .text_color(theme.ink())
            .child(TextElement { input: cx.entity() });
        let input = div()
            .id(ElementId::Name("text-input".into()))
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::show_character_palette))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .w_full()
            .when(!self.enabled, |input| input.opacity(DISABLED_OPACITY));
        match self.chrome {
            TextInputChrome::Plain => input.child(text).into_any_element(),
            TextInputChrome::Field => {
                let field = div()
                    .flex()
                    .items_center()
                    .w_full()
                    .min_h(FIELD_HEIGHT)
                    .px(Space::MD)
                    // A field of several lines keeps the single line's margin above and below.
                    .py((FIELD_HEIGHT - self.style.line_height()) / 2.)
                    .bg(theme.canvas())
                    .child(text);
                input
                    .child(focus_outline(field, focused, Radius::CONTROL, &theme))
                    .into_any_element()
            }
        }
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.buffer.range_from_utf16(&range_utf16);
        actual_range.replace(self.buffer.range_to_utf16(&range));
        Some(self.buffer.text()[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.buffer.range_to_utf16(&self.buffer.selected_range()),
            reversed: self.buffer.is_reversed(),
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select(window, cx, |buffer| buffer.select_utf16(&range_utf16));
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.buffer.len_utf16())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.buffer
            .marked_range()
            .map(|range| self.buffer.range_to_utf16(&range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.buffer.unmark();
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(window, cx, |buffer| {
            buffer.replace_utf16(range_utf16.as_ref(), new_text);
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(window, cx, |buffer| {
            buffer.replace_and_mark_utf16(
                range_utf16.as_ref(),
                new_text,
                new_selected_range_utf16.as_ref(),
            );
        });
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (layout, bounds) = self.last.as_ref()?;
        if layout.text() != self.buffer.text() {
            return None;
        }
        let range = self.buffer.range_from_utf16(&range_utf16);
        let origin = bounds.origin - self.scroll;
        let start = layout.position_for(range.start);
        let end = layout.position_for(range.end);
        Some(Bounds::from_corners(
            origin + start,
            origin + point(end.x.max(start.x), end.y + layout.line_height()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let (layout, bounds) = self.last.as_ref()?;
        if layout.text() != self.buffer.text() {
            return None;
        }
        let offset = layout.offset_for(point - bounds.origin + self.scroll);
        Some(self.buffer.offset_to_utf16(offset))
    }
}

/// The text, its selection and the caret, as the input's last frame laid them out.
struct TextElement {
    input: Entity<TextInput>,
}

struct Prepaint {
    layout: InputLayout,
    selection: Vec<PaintQuad>,
    caret: Option<PaintQuad>,
}

/// The input's text and its runs: the placeholder when it's empty, the IME's marked range
/// underlined.
fn shaped_runs(input: &TextInput, window: &Window, theme: Theme) -> (SharedString, Vec<TextRun>) {
    let style = window.text_style();
    let (text, color): (SharedString, Hsla) = if input.buffer.is_empty() {
        (input.placeholder.clone(), theme.ink_subtle())
    } else {
        (input.buffer.text().to_owned().into(), style.color)
    };
    let run = TextRun {
        len: text.len(),
        font: style.font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let runs = match input.buffer.marked_range() {
        Some(marked) if !input.buffer.is_empty() => vec![
            TextRun {
                len: marked.start,
                ..run.clone()
            },
            TextRun {
                len: marked.end - marked.start,
                underline: Some(UnderlineStyle {
                    color: Some(run.color),
                    thickness: px(1.),
                    wavy: false,
                }),
                ..run.clone()
            },
            TextRun {
                len: text.len() - marked.end,
                ..run
            },
        ]
        .into_iter()
        .filter(|run| run.len > 0)
        .collect(),
        _ => vec![run],
    };
    (text, runs)
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let theme = cx.theme();
        let input = self.input.read(cx);
        let (text, runs) = shaped_runs(input, window, theme);
        let multi_line = input.buffer.is_multi_line();
        let lines = input.lines.clone();
        let line_height = window.line_height();
        let font_size = window.text_style().font_size.to_pixels(window.rem_size());
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if !multi_line {
            style.size.height = line_height.into();
            return (window.request_layout(style, [], cx), ());
        }
        // Several lines: as many as the text wraps to at the width it's given, within `lines`.
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.or(match available.width {
                gpui::AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let count = InputLayout::shape(&text, &runs, font_size, line_height, width, window)
                .map_or(1, |layout| layout.visual_lines());
            let shown = count.clamp(*lines.start(), *lines.end());
            #[allow(clippy::cast_precision_loss, reason = "a handful of lines")]
            let height = line_height * shown as f32;
            size(width.unwrap_or_default(), height)
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let theme = cx.theme();
        let input = self.input.read(cx);
        let (text, runs) = shaped_runs(input, window, theme);
        let line_height = window.line_height();
        let font_size = window.text_style().font_size.to_pixels(window.rem_size());
        let wrap = input.buffer.is_multi_line().then_some(bounds.size.width);
        let layout = InputLayout::shape(&text, &runs, font_size, line_height, wrap, window)
            .unwrap_or_else(|| InputLayout::empty(line_height));
        let selected = input.buffer.selected_range();
        let cursor = if input.buffer.is_empty() {
            0
        } else {
            input.buffer.cursor()
        };
        let caret_at = layout.position_for(cursor);
        let enabled = input.enabled;
        self.input.update(cx, |input, _| {
            input.scroll_to_caret(caret_at, bounds.size, line_height);
        });
        let scroll = self.input.read(cx).scroll;
        let origin = bounds.origin - scroll;
        let selection = if selected.is_empty() || input_is_empty(&self.input, cx) {
            Vec::new()
        } else {
            layout
                .selection_rects(selected, bounds.size.width.max(layout.width()), origin)
                .into_iter()
                .map(|rect| fill(rect, theme.glacier().opacity(0.25)))
                .collect()
        };
        let caret = (selected_is_caret(&self.input, cx) && enabled).then(|| {
            fill(
                Bounds::new(origin + caret_at, size(CARET_WIDTH, line_height)),
                theme.glacier(),
            )
        });
        Prepaint {
            layout,
            selection,
            caret,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let input = self.input.read(cx);
        let focus_handle = input.focus_handle.clone();
        let scroll = input.scroll;
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let line_height = window.line_height();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for quad in prepaint.selection.drain(..) {
                window.paint_quad(quad);
            }
            prepaint
                .layout
                .paint(bounds.origin - scroll, line_height, window, cx);
            if focus_handle.is_focused(window)
                && let Some(caret) = prepaint.caret.take()
            {
                window.paint_quad(caret);
            }
        });
        let layout = std::mem::replace(&mut prepaint.layout, InputLayout::empty(line_height));
        self.input.update(cx, |input, _| {
            input.last = Some((layout, bounds));
        });
    }
}

fn input_is_empty(input: &Entity<TextInput>, cx: &App) -> bool {
    input.read(cx).buffer.is_empty()
}

fn selected_is_caret(input: &Entity<TextInput>, cx: &App) -> bool {
    input.read(cx).buffer.selected_range().is_empty()
}
