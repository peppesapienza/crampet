//! `Form` in `.formStyle(.grouped)`: sections of rows on rounded fills, a hairline between rows,
//! the way the system's Settings draw them.

use gpui::prelude::*;
use gpui::{AnyElement, App, SharedString, Window, div, px};

use crate::tokens::{Radius, Space, TextStyle, TypeStyled};
use crate::{ActiveTheme, HairlineDivider};

/// The sections, padded from the window's edges.
#[derive(IntoElement, Default)]
pub struct Form {
    sections: Vec<AnyElement>,
}

impl std::fmt::Debug for Form {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Form")
            .field("sections", &self.sections.len())
            .finish()
    }
}

impl Form {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for Form {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.sections.extend(elements);
    }
}

impl RenderOnce for Form {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        // Measured on macOS 27: 20 pt around and 10 pt between sections, here the nearest steps.
        div()
            .flex()
            .flex_col()
            .gap(Space::MD)
            .p(Space::LG)
            .bg(theme.canvas())
            .text_style(TextStyle::Body)
            .text_color(theme.ink())
            .children(self.sections)
    }
}

/// A section: its rows on one fill, with an optional header above and footer below.
#[derive(IntoElement, Default)]
pub struct FormSection {
    header: Option<SharedString>,
    footer: Option<AnyElement>,
    rows: Vec<AnyElement>,
}

impl std::fmt::Debug for FormSection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormSection")
            .field("header", &self.header)
            .field("rows", &self.rows.len())
            .finish_non_exhaustive()
    }
}

impl FormSection {
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn header(mut self, header: impl Into<SharedString>) -> Self {
        self.header = Some(header.into());
        self
    }

    #[must_use]
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }
}

impl ParentElement for FormSection {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.rows.extend(elements);
    }
}

impl RenderOnce for FormSection {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .gap(Space::SM)
            .children(self.header.map(|header| {
                div()
                    .px(Space::MD)
                    .text_style(TextStyle::Headline)
                    .text_color(theme.ink())
                    .child(header)
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(Radius::PANEL)
                    .bg(theme.raised())
                    .children(self.rows.into_iter().enumerate().flat_map(|(index, row)| {
                        let divider = (index > 0).then(|| {
                            div()
                                .px(Space::MD)
                                .child(HairlineDivider)
                                .into_any_element()
                        });
                        divider.into_iter().chain([row])
                    })),
            )
            .children(self.footer.map(|footer| {
                div()
                    .px(Space::MD)
                    .text_style(TextStyle::Callout)
                    .text_color(theme.ink_subtle())
                    .child(footer)
            }))
    }
}

/// A row: the label on the leading edge and the control on the trailing one, or one element
/// across, as a `Text` alone in a section.
#[derive(IntoElement)]
pub struct FormRow {
    label: Option<AnyElement>,
    content: Option<AnyElement>,
}

impl std::fmt::Debug for FormRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormRow").finish_non_exhaustive()
    }
}

impl FormRow {
    pub fn new(label: impl IntoElement, control: impl IntoElement) -> Self {
        Self {
            label: Some(label.into_any_element()),
            content: Some(control.into_any_element()),
        }
    }

    pub fn text(content: impl IntoElement) -> Self {
        Self {
            label: Some(content.into_any_element()),
            content: None,
        }
    }
}

impl RenderOnce for FormRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // Measured: 40 pt with a 24 pt control, 10 pt in from the fill's edges.
        div()
            .flex()
            .items_center()
            .gap(Space::MD)
            .min_h(px(36.))
            .px(Space::MD)
            .py(Space::SM)
            .children(
                self.label
                    .map(|label| div().flex_1().min_w_0().child(label)),
            )
            .children(self.content.map(|control| div().flex_none().child(control)))
    }
}
