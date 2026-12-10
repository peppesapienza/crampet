//! The screens' own small views that aren't the design system's (the rest moved there, #317).

use gpui::prelude::*;
use gpui::{Div, Hsla, SharedString, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{TextStyle, Theme, TypeStyled, wash};

pub fn chevron_right(theme: Theme) -> Div {
    div().child(
        Icon::ChevronRight
            .image()
            .size(px(12.))
            .color(theme.ink_subtle()),
    )
}

/// A wash of `color` behind a row, as a mark's background.
pub fn washed(color: Hsla) -> Hsla {
    wash(color)
}

/// A footnote under a group: caption type, subtle.
pub fn footnote(text: impl Into<SharedString>, theme: Theme) -> Div {
    div()
        .text_style(TextStyle::Caption)
        .text_color(theme.ink_subtle())
        .child(text.into())
}
