//! `Panel.swift`: a flat content panel, surface on canvas, a hairline instead of a shadow (D56).
//! On its own its content is padded; under a title bar, as the prototype's `panel-h`, the content
//! is rows that pad themselves, as a table's.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, FontWeight, SharedString, Window, div};

use crate::tokens::{Height, Radius, Space, Stroke, TextStyle, TypeStyled};
use crate::{ActiveTheme, Theme};

#[derive(IntoElement)]
pub struct Panel {
    title: Option<SharedString>,
    trailing: Option<AnyElement>,
    flush: bool,
    children: Vec<AnyElement>,
}

impl std::fmt::Debug for Panel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Panel")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

impl Panel {
    /// A panel without a title bar, its content padded.
    pub fn new() -> Self {
        Self {
            title: None,
            trailing: None,
            flush: false,
            children: Vec::new(),
        }
    }

    /// A panel under a title bar.
    pub fn titled(title: impl Into<SharedString>) -> Self {
        Self {
            title: Some(title.into()),
            ..Self::new()
        }
    }

    /// A section of a [flush page](crate::Page::flush) rather than a box on it.
    #[must_use]
    pub fn flush(mut self) -> Self {
        self.flush = true;
        self
    }

    /// On the title bar's trailing edge, in the subtle ink.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }
}

impl Default for Panel {
    fn default() -> Self {
        Self::new()
    }
}

impl ParentElement for Panel {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Panel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let panel = div().flex().flex_col().w_full();
        let flush = self.flush;
        let panel = if flush {
            panel
                .border_b(Stroke::HAIRLINE)
                .border_color(theme.hairline())
        } else {
            panel_surface(panel, &theme)
        };
        match self.title {
            Some(title) => panel
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .px(if flush { Space::LG } else { Space::MD })
                        .min_h(Height::ROW + Space::XS)
                        .when(flush, |bar| bar.bg(theme.sidebar()))
                        .whitespace_nowrap()
                        .child(
                            div()
                                .text_style(TextStyle::Callout)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.ink())
                                .child(title),
                        )
                        .child(div().flex_1().min_w(Space::SM))
                        .children(self.trailing.map(|trailing| {
                            div()
                                .text_style(TextStyle::Callout)
                                .text_color(theme.ink_subtle())
                                .child(trailing)
                        })),
                )
                .child(HairlineDivider)
                .children(self.children),
            None => panel.p(Space::LG).children(self.children),
        }
    }
}

/// A divider between a table's or panel's rows.
#[derive(Debug, Clone, Copy, IntoElement)]
pub struct HairlineDivider;

impl RenderOnce for HairlineDivider {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .w_full()
            .h(Stroke::HAIRLINE)
            .flex_none()
            .bg(cx.theme().hairline())
    }
}

/// Rounds a panel's last row at the bottom, for one with a background of its own: GPUI clips
/// to the panel's rectangle, not to its corners.
pub fn panel_end<E: Styled>(row: E) -> E {
    row.rounded_b(Radius::PANEL - Stroke::HAIRLINE)
}

/// The panel's surface, hairline and corners, for rows or an editor that is a panel without a
/// title bar.
pub fn panel_surface(element: Div, theme: &Theme) -> Div {
    element
        .bg(theme.surface())
        .border(Stroke::HAIRLINE)
        .border_color(theme.hairline())
        .rounded(Radius::PANEL)
        .overflow_hidden()
}
