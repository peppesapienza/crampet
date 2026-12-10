//! `InspectorSection.swift`: a titled group in the window's inspector, as the prototype draws it:
//! an uppercase caption over its rows, flat on the sidebar rather than in a grouped form's box.

use gpui::Div;
use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, ElementId, SharedString, Stateful, Window, div, px};

use crate::tokens::{Space, TextStyle, TypeStyled};
use crate::{ActiveTheme, Icon, SectionLabel, Theme, Tooltip};

#[derive(IntoElement)]
pub struct InspectorSection {
    title: SharedString,
    children: Vec<AnyElement>,
    footer: Option<AnyElement>,
}

impl std::fmt::Debug for InspectorSection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InspectorSection")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

impl InspectorSection {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            children: Vec::new(),
            footer: None,
        }
    }

    /// Under the rows, in the subtle ink.
    #[must_use]
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }
}

impl ParentElement for InspectorSection {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for InspectorSection {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        // The prototype's 16 pt under the title, with rows and the footer on the scale's 8.
        div()
            .flex()
            .flex_col()
            .w_full()
            .child(div().pb(Space::LG).child(SectionLabel::new(self.title)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::SM)
                    .text_style(TextStyle::Callout)
                    .children(self.children),
            )
            .children(self.footer.map(|footer| {
                div()
                    .pt(Space::SM)
                    .text_style(TextStyle::Callout)
                    .text_color(cx.theme().ink_subtle())
                    .child(footer)
            }))
    }
}

/// An inspector row, Swift's `.inspector` labeled-content style: the name subtle on the leading
/// edge, the value on the trailing one.
#[derive(IntoElement)]
pub struct InspectorRow {
    label: SharedString,
    value: AnyElement,
}

impl std::fmt::Debug for InspectorRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InspectorRow")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl InspectorRow {
    pub fn new(label: impl Into<SharedString>, value: impl IntoElement) -> Self {
        Self {
            label: label.into(),
            value: value.into_any_element(),
        }
    }
}

impl RenderOnce for InspectorRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .items_baseline()
            .gap(Space::MD)
            .w_full()
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(theme.ink_subtle())
                    .child(self.label),
            )
            .child(div().flex_1().min_w(Space::MD))
            // The value gives way before the label, down to nothing, and truncates itself.
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_color(theme.ink())
                    .text_right()
                    .child(self.value),
            )
    }
}

/// `CopyableValue`: a long value on one line, truncated in the middle, `value` in full on hover,
/// copied on click, and "Copied" for a moment after. The caller copies it and keeps which value
/// was just copied; `shown` may be shorter than `value`, as `~/…` is.
pub fn copyable_value(
    id: impl Into<ElementId>,
    shown: impl Into<SharedString>,
    value: impl Into<SharedString>,
    copied: bool,
    theme: Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let shown = shown.into();
    let value = value.into();
    div()
        .id(id)
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis_middle()
        .cursor_pointer()
        .tooltip(Tooltip::text(value))
        .on_click(on_click)
        .map(|value| {
            if copied {
                value
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(Space::XS)
                    .text_color(theme.pass())
                    .child(Icon::Check.image().size(px(12.)).color(theme.pass()))
                    .child("Copied")
            } else {
                value.child(shown)
            }
        })
}
