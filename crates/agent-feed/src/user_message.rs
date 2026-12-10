//! `UserMessage.swift`: the person's side of the feed, the markers between its stretches and the
//! chips over it.

use gpui::prelude::*;
use gpui::{App, ElementId, FontWeight, SharedString, Window, div, px};
use unicode_segmentation::UnicodeSegmentation;

use crampet_design_system::{
    ActiveTheme, Icon, Radius, SelectableText, Space, StatusDot, StatusTone, Stroke, TextStyle,
    TypeStyled,
};

/// What the person wrote, on the trailing side as a bubble: the feed's other voice.
#[derive(Debug, IntoElement)]
pub struct UserMessage {
    text: SharedString,
}

impl UserMessage {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
}

impl RenderOnce for UserMessage {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .justify_end()
            .w_full()
            .pl(Space::XXL * 2.)
            .child(
                div()
                    .min_w_0()
                    .px(Space::MD)
                    .py(Space::SM)
                    .bg(theme.raised())
                    .rounded_tl(Radius::SHEET)
                    .rounded_tr(Radius::SHEET)
                    .rounded_bl(Radius::SHEET)
                    .rounded_br(Radius::BADGE)
                    .text_style(TextStyle::Body)
                    .text_color(theme.ink())
                    .child(SelectableText::new(
                        selection_id("user-message", &self.text),
                        self.text,
                    )),
            )
    }
}

/// A decision the person made, folded to one trailing line: "You approved the plan".
#[derive(Debug, IntoElement)]
pub struct UserNote {
    text: SharedString,
}

impl UserNote {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
}

impl RenderOnce for UserNote {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = cx.theme().ink_subtle();
        let person = Icon::UserFilled
            .image()
            .size(Icon::small_size_for(TextStyle::Callout))
            .color(color);
        div().flex().justify_end().w_full().pl(Space::XXL).child(
            div()
                .flex()
                .items_center()
                .gap(Space::XS)
                .min_w_0()
                .text_style(TextStyle::Callout)
                .text_color(color)
                .child(person)
                .child(div().min_w_0().text_right().child(SelectableText::new(
                    selection_id("user-note", &self.text),
                    self.text,
                ))),
        )
    }
}

/// What keeps a bubble's selection: its words, since a feed's bubbles say different things and
/// two that don't can share one.
fn selection_id(kind: &str, text: &str) -> ElementId {
    ElementId::Name(format!("{kind}-{text}").into())
}

/// The marker title's tracking, in points.
const KERNING: f32 = 0.6;

/// A divider between the feed's stretches, such as a session's phases.
#[derive(Debug, IntoElement)]
pub struct FeedMarker {
    title: SharedString,
    detail: Option<SharedString>,
}

impl FeedMarker {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            detail: None,
        }
    }

    #[must_use]
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

impl RenderOnce for FeedMarker {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .items_center()
            .gap(Space::SM)
            .w_full()
            .whitespace_nowrap()
            .text_color(theme.ink_subtle())
            .child(
                // `.kerning(0.6)`: GPUI's text has no letter spacing, so each character is laid
                // out on its own, 0.6 pt apart.
                div()
                    .flex()
                    .flex_none()
                    .gap(px(KERNING))
                    .text_style(TextStyle::Caption)
                    .font_weight(FontWeight::SEMIBOLD)
                    .children(
                        self.title
                            .to_uppercase()
                            .graphemes(true)
                            .map(|character| SharedString::from(character.to_owned()))
                            .collect::<Vec<_>>(),
                    ),
            )
            .children(
                self.detail
                    .map(|detail| div().code_style(TextStyle::Caption).child(detail)),
            )
            .child(div().flex_1().h(Stroke::HAIRLINE).bg(theme.hairline()))
    }
}

/// A mono chip for context that stays in view: the model and what the session spent.
#[derive(Debug, IntoElement)]
pub struct ContextChip {
    text: SharedString,
}

impl ContextChip {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into() }
    }
}

impl RenderOnce for ContextChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex_none()
            .whitespace_nowrap()
            .px(Space::SM)
            .py(Space::XXS)
            .rounded(Radius::CONTROL)
            .bg(theme.surface())
            .border(Stroke::HAIRLINE)
            .border_color(theme.hairline())
            .code_style(TextStyle::Subheadline)
            .text_color(theme.ink_muted())
            .child(self.text)
    }
}

/// Where the session stands, as a chip beside the context one: a dot in the tone, the words in
/// ink, so the header stays quiet while the feed's card carries the colour.
#[derive(Debug, IntoElement)]
pub struct StatusChip {
    title: SharedString,
    tone: StatusTone,
}

impl StatusChip {
    pub fn new(title: impl Into<SharedString>, tone: StatusTone) -> Self {
        Self {
            title: title.into(),
            tone,
        }
    }
}

impl RenderOnce for StatusChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(Space::XS)
            .whitespace_nowrap()
            .px(Space::SM)
            .py(Space::XXS)
            .rounded(Radius::CONTROL)
            .bg(theme.surface())
            .border(Stroke::HAIRLINE)
            .border_color(theme.hairline())
            .text_style(TextStyle::Callout)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.ink_muted())
            .child(StatusDot::new(
                ElementId::Name(format!("status-chip-{}", self.title).into()),
                self.tone,
            ))
            .child(self.title)
    }
}
