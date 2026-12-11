//! `SectionLabel.swift`: the uppercase caption over a group of rows, in the sidebar and the
//! inspector alike, as the prototype's `ititle`.

use gpui::prelude::*;
use gpui::{App, FontWeight, SharedString, Window, div};

use crate::ActiveTheme;
use crate::tokens::{TextStyle, TypeStyled};

/// The name of a group of rows, in sentence case: capitals would need the letter spacing GPUI
/// doesn't have.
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
            .child(self.title)
    }
}
