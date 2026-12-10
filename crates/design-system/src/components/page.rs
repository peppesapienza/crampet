//! `Page.swift`: a page of the window's content column, its header then its content, inside the
//! prototype's margins; and `PageHeader`, a page's title over a subtle line with its actions on the
//! trailing edge, as the prototype's `h-row`.

use gpui::prelude::*;
use gpui::{AnyElement, App, ElementId, FontWeight, SharedString, Window, div};

use crate::ActiveTheme;
use crate::tokens::{Space, TextStyle, TypeStyled};

/// A page that scrolls by default. A page whose content scrolls on its own (an editor) is built
/// with [`Page::fixed`] and fills the column instead.
#[derive(IntoElement)]
pub struct Page {
    id: ElementId,
    scrolls: bool,
    header: Option<AnyElement>,
    children: Vec<AnyElement>,
}

impl std::fmt::Debug for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Page")
            .field("id", &self.id)
            .field("scrolls", &self.scrolls)
            .finish_non_exhaustive()
    }
}

impl Page {
    /// `id` keeps the scroll position across frames.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            scrolls: true,
            header: None,
            children: Vec::new(),
        }
    }

    pub fn fixed(id: impl Into<ElementId>) -> Self {
        Self {
            scrolls: false,
            ..Self::new(id)
        }
    }

    #[must_use]
    pub fn header(mut self, header: impl IntoElement) -> Self {
        self.header = Some(header.into_any_element());
        self
    }
}

impl ParentElement for Page {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Page {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let page = div()
            .flex()
            .flex_col()
            .gap(Space::LG)
            .p(Space::XL)
            .w_full()
            .children(self.header)
            .children(self.children);
        let column = div().id(self.id).size_full();
        if self.scrolls {
            column.overflow_y_scroll().child(page)
        } else {
            column.child(page.h_full())
        }
    }
}

#[derive(IntoElement)]
pub struct PageHeader {
    title: SharedString,
    subtitle: SharedString,
    actions: Vec<AnyElement>,
}

impl std::fmt::Debug for PageHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageHeader")
            .field("title", &self.title)
            .field("subtitle", &self.subtitle)
            .finish_non_exhaustive()
    }
}

impl PageHeader {
    pub fn new(title: impl Into<SharedString>, subtitle: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            subtitle: subtitle.into(),
            actions: Vec::new(),
        }
    }

    /// On the trailing edge, in order.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for PageHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .items_start()
            .gap(Space::LG)
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::XXS)
                    .child(
                        div()
                            .text_style(TextStyle::Title2)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.ink())
                            .child(self.title),
                    )
                    .child(
                        div()
                            .text_style(TextStyle::Callout)
                            .text_color(theme.ink_subtle())
                            .child(self.subtitle),
                    ),
            )
            .child(div().flex_1().min_w(Space::MD))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::SM)
                    .children(self.actions),
            )
    }
}
