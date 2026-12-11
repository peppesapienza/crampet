//! `Page.swift`: a page of the window's content column, its header then its content, inside the
//! prototype's margins; and `PageHeader`, a page's title over a subtle line with its actions on the
//! trailing edge, as the prototype's `h-row`.

use gpui::prelude::*;
use gpui::{AnyElement, App, ElementId, Pixels, SharedString, Styled, Window, div, px, relative};

use crate::ActiveTheme;
use crate::tokens::{Height, Space, Stroke, TextStyle, TypeStyled};

/// A screen: its [`PageHeader`] in a bar across the top, and under it content that scrolls. A page
/// whose content scrolls on its own (an editor) is built with [`Page::fixed`] and fills the
/// column instead. A page of rows runs edge to edge with [`Page::flush`]; one of settings keeps a
/// readable width with [`Page::readable`].
#[derive(IntoElement)]
pub struct Page {
    id: ElementId,
    scrolls: bool,
    flush: bool,
    max_width: Option<Pixels>,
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
            flush: false,
            max_width: None,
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

    /// Without padding or gaps: rows, tables and editors that meet the pane's edges.
    #[must_use]
    pub fn flush(mut self) -> Self {
        self.flush = true;
        self
    }

    /// Content no wider than a form is comfortable to read.
    #[must_use]
    pub fn readable(mut self) -> Self {
        self.max_width = Some(px(760.));
        self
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
            .w_full()
            .when(!self.flush, |page| page.gap(Space::LG).p(Space::LG))
            .when_some(self.max_width, Styled::max_w)
            .children(self.children);
        let body = div().id(self.id).flex_1().min_h_0().w_full();
        div()
            .flex()
            .flex_col()
            .size_full()
            .children(self.header)
            .child(if self.scrolls {
                body.overflow_y_scroll().child(page)
            } else {
                body.child(page.h_full())
            })
    }
}

/// A pane's bar: what it shows, a line about it, and its actions.
#[derive(IntoElement)]
pub struct PageHeader {
    leading: Option<AnyElement>,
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
            leading: None,
            title: title.into(),
            subtitle: subtitle.into(),
            actions: Vec::new(),
        }
    }

    /// Before the title: the way back to the page it was opened from.
    #[must_use]
    pub fn leading(mut self, leading: impl IntoElement) -> Self {
        self.leading = Some(leading.into_any_element());
        self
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
            .flex_none()
            .items_center()
            .gap(Space::SM)
            .w_full()
            .h(Height::BAR)
            .px(Space::LG)
            .border_b(Stroke::HAIRLINE)
            .border_color(theme.hairline())
            .whitespace_nowrap()
            .children(self.leading)
            .child(
                div()
                    .flex_none()
                    .max_w(relative(0.6))
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_style(TextStyle::Headline)
                    .text_color(theme.ink())
                    .child(self.title),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_style(TextStyle::Callout)
                    .text_color(theme.ink_subtle())
                    .child(self.subtitle),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(Space::SM)
                    .children(self.actions),
            )
    }
}
