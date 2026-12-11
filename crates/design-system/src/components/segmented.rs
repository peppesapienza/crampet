//! `Picker` in `.pickerStyle(.segmented)`: equal segments on a track, the chosen one filled with
//! the accent as the system fills it, hairlines between the others. [`crate::TabPicker`] is the
//! flatter one the screens switch tabs with (D56).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, ElementId, SharedString, Window, div, px};

use crate::ActiveTheme;
use crate::tokens::{Radius, Space, TextStyle, TypeStyled};

type SelectHandler = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct SegmentedControl {
    id: ElementId,
    segments: Vec<SharedString>,
    selected: usize,
    on_select: Option<SelectHandler>,
}

impl std::fmt::Debug for SegmentedControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SegmentedControl")
            .field("segments", &self.segments)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl SegmentedControl {
    pub fn new(
        id: impl Into<ElementId>,
        segments: impl IntoIterator<Item = impl Into<SharedString>>,
    ) -> Self {
        Self {
            id: id.into(),
            segments: segments.into_iter().map(Into::into).collect(),
            selected: 0,
            on_select: None,
        }
    }

    #[must_use]
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }

    #[must_use]
    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SegmentedControl {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let selected = self.selected;
        let count = self.segments.len();
        // A grid's equal columns: every segment as wide as the widest, as the system draws them.
        div()
            .id(self.id)
            .grid()
            .grid_cols(u16::try_from(count).unwrap_or(u16::MAX))
            .flex_none()
            .h(px(24.))
            .rounded(Radius::CONTROL)
            .bg(theme.raised())
            .text_style(TextStyle::Callout)
            .children(self.segments.into_iter().enumerate().map(|(index, title)| {
                let chosen = index == selected;
                // The hairline sits between two segments that aren't chosen.
                let divided = index > 0 && index != selected && index - 1 != selected;
                let on_select = self.on_select.clone();
                div()
                    .id(index)
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(Space::MD)
                    .rounded(Radius::CONTROL)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .when_else(
                        chosen,
                        |segment| {
                            segment
                                .bg(theme.primary_action())
                                .text_color(theme.primary_action_ink())
                        },
                        |segment| segment.text_color(theme.ink_muted()),
                    )
                    .when(divided, |segment| {
                        segment.child(
                            div()
                                .absolute()
                                .left_0()
                                .top(px(6.))
                                .bottom(px(6.))
                                .w(px(1.))
                                .bg(theme.hairline_strong()),
                        )
                    })
                    .when_some(on_select, |segment, on_select| {
                        segment.on_click(move |_, window, cx| on_select(index, window, cx))
                    })
                    .child(title)
            }))
    }
}
