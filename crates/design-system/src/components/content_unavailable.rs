//! A screen with nothing to show: an icon, a title, what's wrong, and what to do, centred.

use gpui::prelude::*;
use gpui::{AnyElement, App, FontWeight, SharedString, Window, div, px};

use crate::tokens::{Space, TextStyle, TypeStyled};
use crate::{ActiveTheme, Icon};

#[derive(IntoElement)]
pub struct ContentUnavailable {
    icon: Icon,
    title: SharedString,
    description: Option<AnyElement>,
    actions: Vec<AnyElement>,
}

impl std::fmt::Debug for ContentUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContentUnavailable")
            .field("icon", &self.icon)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

impl ContentUnavailable {
    pub fn new(title: impl Into<SharedString>, icon: Icon) -> Self {
        Self {
            icon,
            title: title.into(),
            description: None,
            actions: Vec::new(),
        }
    }

    #[must_use]
    pub fn description(mut self, description: impl IntoElement) -> Self {
        self.description = Some(description.into_any_element());
        self
    }

    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for ContentUnavailable {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(Space::SM)
            .size_full()
            .min_h(px(200.))
            .p(Space::XL)
            .child(self.icon.image().size(px(40.)).color(theme.ink_subtle()))
            .child(
                div()
                    .text_style(TextStyle::Title2)
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.ink())
                    .text_center()
                    .child(self.title),
            )
            .children(self.description.map(|description| {
                div()
                    .max_w(px(420.))
                    .text_style(TextStyle::Callout)
                    .text_color(theme.ink_muted())
                    .text_center()
                    .child(description)
            }))
            .when(!self.actions.is_empty(), |view| {
                view.child(
                    div()
                        .flex()
                        .gap(Space::SM)
                        .pt(Space::SM)
                        .children(self.actions),
                )
            })
    }
}
