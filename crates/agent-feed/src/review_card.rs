//! `ReviewCard.swift`: what the session waits on, at the feed's end: a question, an action to
//! allow, work to approve (shadcn's Confirmation).

use gpui::prelude::*;
use gpui::{AnyElement, App, FontWeight, Hsla, SharedString, Window, div};

use crampet_design_system::{
    ActiveTheme, HairlineDivider, Icon, Radius, Space, StatusTone, Stroke, TextStyle, Theme,
    TypeStyled,
};

/// The card. Its tone says whether it waits (`Attention`, washed and outlined in it) or tells how
/// it ended (only the title in the tone, on a neutral card).
#[derive(IntoElement)]
pub struct ReviewCard {
    title: SharedString,
    icon: Icon,
    tone: StatusTone,
    children: Vec<AnyElement>,
    actions: Vec<AnyElement>,
}

impl std::fmt::Debug for ReviewCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReviewCard")
            .field("title", &self.title)
            .field("tone", &self.tone)
            .finish_non_exhaustive()
    }
}

/// The title's colour and whether the card waits.
pub fn accent(tone: StatusTone, theme: &Theme) -> (Hsla, bool) {
    let color = if tone == StatusTone::Neutral {
        theme.ink_muted()
    } else {
        tone.color(theme)
    };
    (color, tone == StatusTone::Attention)
}

impl ReviewCard {
    /// A card that waits.
    pub fn new(title: impl Into<SharedString>, icon: Icon) -> Self {
        Self {
            title: title.into(),
            icon,
            tone: StatusTone::Attention,
            children: Vec::new(),
            actions: Vec::new(),
        }
    }

    #[must_use]
    pub fn tone(mut self, tone: StatusTone) -> Self {
        self.tone = tone;
        self
    }

    /// A button in the row under the content.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl ParentElement for ReviewCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ReviewCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (accent, waits) = accent(self.tone, &theme);
        let header = div()
            .flex()
            .items_center()
            .gap(Space::XS)
            .w_full()
            .px(Space::MD)
            .py(Space::SM)
            .bg(if waits {
                accent.opacity(0.06)
            } else {
                theme.raised()
            })
            .text_style(TextStyle::Callout)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(accent)
            .child(
                self.icon
                    .image()
                    .size(Icon::size_for(TextStyle::Callout))
                    .color(accent),
            )
            .child(self.title);
        let has_actions = !self.actions.is_empty();
        let body = div()
            .flex()
            .flex_col()
            .gap(Space::MD)
            .w_full()
            .p(Space::MD)
            .text_style(TextStyle::Body)
            .text_color(theme.ink())
            .children(self.children)
            .when(has_actions, |body| {
                body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .children(self.actions),
                )
            });
        div()
            .flex()
            .flex_col()
            .w_full()
            .bg(theme.surface())
            .border(Stroke::HAIRLINE)
            .border_color(if waits {
                accent.opacity(0.45)
            } else {
                theme.hairline_strong()
            })
            .rounded(Radius::PANEL)
            .overflow_hidden()
            .child(header)
            .child(HairlineDivider)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crampet_design_system::Appearance;

    #[test]
    fn only_attention_waits_and_neutral_reads_in_muted_ink() {
        let theme = Theme::new(Appearance::Light);
        assert_eq!(
            accent(StatusTone::Attention, &theme),
            (theme.attention(), true)
        );
        assert_eq!(accent(StatusTone::Pass, &theme), (theme.pass(), false));
        assert_eq!(
            accent(StatusTone::Neutral, &theme),
            (theme.ink_muted(), false)
        );
    }
}
