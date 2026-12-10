//! `TabPicker.swift`: tabs as a flat segmented control, the selected tab raised with a strong
//! hairline, on a surface group. The system's segmented picker draws in glass, which reads as a
//! second design (D56).

use gpui::prelude::*;
use gpui::{App, ElementId, SharedString, Window, div};

use crate::ActiveTheme;
use crate::tokens::{Radius, Space, Stroke, TextStyle, TypeStyled};

type SelectHandler = Box<dyn Fn(usize, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct TabPicker {
    id: ElementId,
    tabs: Vec<SharedString>,
    selected: usize,
    on_select: Option<SelectHandler>,
}

impl std::fmt::Debug for TabPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TabPicker")
            .field("tabs", &self.tabs)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl TabPicker {
    pub fn new(
        id: impl Into<ElementId>,
        tabs: impl IntoIterator<Item = impl Into<SharedString>>,
    ) -> Self {
        Self {
            id: id.into(),
            tabs: tabs.into_iter().map(Into::into).collect(),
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
        self.on_select = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for TabPicker {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let on_select = self.on_select.map(std::rc::Rc::new);
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .gap(Space::XXS)
            .p(Space::XXS)
            .rounded(Radius::GROUP)
            .bg(theme.surface())
            .border(Stroke::HAIRLINE)
            .border_color(theme.hairline())
            .children(self.tabs.into_iter().enumerate().map(|(index, title)| {
                let selected = index == self.selected;
                let on_select = on_select.clone();
                div()
                    .id(index)
                    .px(Space::MD)
                    .py(Space::XS)
                    .rounded(Radius::CONTROL)
                    .border(Stroke::HAIRLINE)
                    .text_style(TextStyle::Callout)
                    .when_else(
                        selected,
                        |tab| {
                            tab.bg(theme.raised())
                                .border_color(theme.hairline_strong())
                                .text_color(theme.ink())
                        },
                        |tab| {
                            tab.border_color(gpui::transparent_black())
                                .text_color(theme.ink_muted())
                        },
                    )
                    .when_some(on_select, |tab, on_select| {
                        tab.on_click(move |_, window, cx| on_select(index, window, cx))
                    })
                    .child(title)
            }))
    }
}
