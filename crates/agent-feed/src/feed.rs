//! `Feed.swift`: an agent session as a feed, one readable column of messages, traces and the card
//! that waits, over a docked composer. It's read from its end, so it opens there and stays there
//! as it grows: GPUI's `list` following its tail, as Swift's bottom scroll anchors.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Context, FollowMode, ListAlignment, ListState, Pixels, Window, div,
    list, px,
};

use crampet_design_system::{ActiveTheme, HairlineDivider, Space};

/// The column's width: a line of prose stays near 90 characters at the body size.
pub const COLUMN_WIDTH: Pixels = px(720.);

/// Builds one of the feed's rows each time the list lays it out.
pub type FeedItem = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// The feed: `cx.new(|_| Feed::new())`, then `push` rows as the session writes them.
pub struct Feed {
    items: Vec<FeedItem>,
    list: ListState,
    composer: Option<AnyView>,
}

impl std::fmt::Debug for Feed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Feed")
            .field("items", &self.items.len())
            .field("composer", &self.composer.is_some())
            .finish_non_exhaustive()
    }
}

impl Default for Feed {
    fn default() -> Self {
        Self::new()
    }
}

impl Feed {
    pub fn new() -> Self {
        // Measured past the viewport so a jump to the end doesn't lay out blank rows first.
        let list = ListState::new(0, ListAlignment::Top, px(1000.));
        list.set_follow_mode(FollowMode::Tail);
        Self {
            items: Vec::new(),
            list,
            composer: None,
        }
    }

    /// Docks `composer` under the column, as Swift's bottom safe-area inset.
    #[must_use]
    pub fn composer(mut self, composer: impl Into<AnyView>) -> Self {
        self.composer = Some(composer.into());
        self
    }

    /// Adds a row at the end; the feed follows it unless the reader scrolled up.
    pub fn push(
        &mut self,
        item: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) {
        let ix = self.items.len();
        self.items.push(Rc::new(item));
        self.list.splice(ix..ix, 1);
        cx.notify();
    }

    /// Rebuilds the row at `ix`, as a trace that grows or a card that resolves.
    ///
    /// # Panics
    /// When `ix` is past the end.
    pub fn replace(
        &mut self,
        ix: usize,
        item: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) {
        self.items[ix] = Rc::new(item);
        self.list.splice(ix..ix + 1, 1);
        cx.notify();
    }

    /// Replaces every row, as a session read back from its log; the feed opens at its end.
    pub fn set_items(&mut self, items: Vec<FeedItem>, cx: &mut Context<Self>) {
        self.items = items;
        self.list.reset(self.items.len());
        self.list.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The list's scroll state, for a caller that scrolls it or asks whether it follows the end.
    pub fn list_state(&self) -> &ListState {
        &self.list
    }
}

impl Render for Feed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.items.clone();
        let last = items.len().saturating_sub(1);
        // Swift's column: `Space.lg` above and below, `Space.md` between rows.
        let rows = list(self.list.clone(), move |ix, window, cx| {
            div()
                .w_full()
                .flex()
                .justify_center()
                .px(Space::XL)
                .pt(if ix == 0 { Space::LG } else { px(0.) })
                .pb(if ix == last { Space::LG } else { Space::MD })
                .child(
                    div()
                        .w_full()
                        .max_w(COLUMN_WIDTH)
                        .child((items[ix])(window, cx)),
                )
                .into_any_element()
        })
        .flex_1()
        .w_full();
        let canvas = cx.theme().canvas();
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(rows)
            .children(self.composer.clone().map(|composer| {
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .flex_none()
                    .bg(canvas)
                    .child(HairlineDivider)
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .w_full()
                            .px(Space::XL)
                            .pt(Space::MD)
                            .pb(Space::LG)
                            .child(div().w_full().max_w(COLUMN_WIDTH).child(composer)),
                    )
            }))
    }
}
