//! Who speaks, as a badge, and one agent turn.

use gpui::prelude::*;
use gpui::{AnyElement, App, FontWeight, SharedString, Window, div, px};
use unicode_segmentation::UnicodeSegmentation;

use crampet_design_system::{ActiveTheme, ColorToken, Radius, Space, TextStyle, TypeStyled};

/// Who speaks in a feed: a name, the letter its badge shows and the tint that tells it from the
/// other agents.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AgentIdentity {
    pub name: SharedString,
    pub initial: SharedString,
    pub tint: ColorToken,
}

impl AgentIdentity {
    /// The initial is the name's first character, uppercased.
    pub fn new(name: impl Into<SharedString>, tint: ColorToken) -> Self {
        let name = name.into();
        let initial = name
            .graphemes(true)
            .next()
            .map_or_else(String::new, str::to_uppercase);
        Self {
            name,
            initial: initial.into(),
            tint,
        }
    }

    #[must_use]
    pub fn initial(mut self, initial: impl Into<SharedString>) -> Self {
        self.initial = initial.into();
        self
    }
}

const BADGE_SIZE: gpui::Pixels = px(24.);

/// An agent's square badge, its initial on its tint.
#[derive(Debug, IntoElement)]
pub struct AgentBadge {
    identity: AgentIdentity,
}

impl AgentBadge {
    pub fn new(identity: AgentIdentity) -> Self {
        Self { identity }
    }
}

impl RenderOnce for AgentBadge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(BADGE_SIZE)
            .rounded(Radius::CONTROL)
            .bg(theme.color(self.identity.tint))
            .text_style(TextStyle::Subheadline)
            .font_weight(FontWeight::BOLD)
            .text_color(theme.canvas())
            .child(self.identity.initial)
    }
}

/// One agent turn: its badge and name, a detail such as the model, then what it said and did.
#[derive(IntoElement)]
pub struct AgentMessage {
    identity: AgentIdentity,
    detail: Option<SharedString>,
    children: Vec<AnyElement>,
}

impl std::fmt::Debug for AgentMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentMessage")
            .field("identity", &self.identity)
            .field("detail", &self.detail)
            .finish_non_exhaustive()
    }
}

impl AgentMessage {
    pub fn new(identity: AgentIdentity) -> Self {
        Self {
            identity,
            detail: None,
            children: Vec::new(),
        }
    }

    #[must_use]
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

impl ParentElement for AgentMessage {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for AgentMessage {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let header = div()
            .flex()
            .items_baseline()
            .gap(Space::SM)
            .whitespace_nowrap()
            .child(
                div()
                    .text_style(TextStyle::Callout)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.ink())
                    .child(self.identity.name.clone()),
            )
            .children(self.detail.map(|detail| {
                div()
                    .min_w_0()
                    .truncate()
                    .code_style(TextStyle::Subheadline)
                    .text_color(theme.ink_subtle())
                    .child(detail)
            }));
        div()
            .flex()
            .items_start()
            .gap(Space::SM)
            .w_full()
            .child(AgentBadge::new(self.identity))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::SM)
                    .flex_1()
                    .min_w_0()
                    // The badge is 24 pt; the name's line sits on its middle.
                    .child(div().flex().items_center().min_h(BADGE_SIZE).child(header))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(Space::SM)
                            .text_style(TextStyle::Body)
                            .text_color(theme.ink())
                            .children(self.children),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_initial_is_the_first_character_uppercased() {
        // When / Then names give their initial, unless one is set
        assert_eq!(
            AgentIdentity::new("worker", ColorToken::Glacier).initial,
            "W"
        );
        assert_eq!(AgentIdentity::new("élan", ColorToken::Iris).initial, "É");
        assert_eq!(AgentIdentity::new("", ColorToken::Iris).initial, "");
        assert_eq!(
            AgentIdentity::new("Planner", ColorToken::Iris)
                .initial("Pl")
                .initial,
            "Pl"
        );
    }
}
