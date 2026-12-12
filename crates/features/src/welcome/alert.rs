//! The alert when a chosen folder can't be opened.

use gpui::prelude::*;
use gpui::{AnyElement, Context, div, px};

use crampet_design_system::{ActiveTheme, Button, ButtonKind, Space, TextStyle, TypeStyled, sheet};

use super::WelcomeView;

impl WelcomeView {
    pub(super) fn failure_alert(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let failure = self.opening.failure.as_ref()?;
        let theme = cx.theme();
        let message = match &failure.hint {
            Some(hint) => format!("{}\n\n{hint}", failure.message),
            None => failure.message.clone(),
        };
        let content = div()
            .flex()
            .flex_col()
            .gap(Space::MD)
            .w(px(260.))
            .p(Space::LG)
            .bg(theme.raised())
            .child(
                div()
                    .text_style(TextStyle::Headline)
                    .text_color(theme.ink())
                    .child("Can't Open This Folder"),
            )
            .child(
                div()
                    .text_style(TextStyle::Callout)
                    .text_color(theme.ink_muted())
                    .child(message),
            )
            .child(
                Button::new("open-failure-ok", "OK")
                    .kind(ButtonKind::Primary)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.opening.failure = None;
                        cx.notify();
                    })),
            );
        Some(sheet("open-failure", content, theme))
    }
}
