//! `SectionLabel.swift`: the uppercase caption over a group of rows, in the sidebar and the
//! inspector alike, as the prototype's `ititle`.

use gpui::prelude::*;
use gpui::{App, FontWeight, SharedString, Window, div};

use crate::ActiveTheme;
use crate::tokens::{TextStyle, TypeStyled};

/// Swift tracks the caption 0.7 pt apart; GPUI has no letter spacing yet, so it's set tight
/// (flagged on #302).
#[derive(Debug, IntoElement)]
pub struct SectionLabel {
    title: SharedString,
}

impl SectionLabel {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
        }
    }
}

impl RenderOnce for SectionLabel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .text_style(TextStyle::Caption)
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().ink_subtle())
            .child(SharedString::from(self.title.to_uppercase()))
    }
}
