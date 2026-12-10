//! Small pills that carry a word or a value inside a row.

use gpui::prelude::*;
use gpui::{Div, ElementId, SharedString, div};

use crate::tokens::{Radius, Space, Stroke, TextStyle, TypeStyled};
use crate::{SelectableText, Theme};
/// A tag, quiet unless it's the filter (`TagChip.swift`).
pub fn tag_chip(tag: impl Into<SharedString>, selected: bool, theme: Theme) -> Div {
    div()
        .flex_none()
        .px(Space::SM)
        .py(Space::XXS)
        .rounded(Radius::BADGE)
        .text_style(TextStyle::Caption)
        .whitespace_nowrap()
        .map(|chip| {
            if selected {
                chip.bg(theme.glacier()).text_color(theme.canvas())
            } else {
                chip.bg(theme.raised()).text_color(theme.ink_muted())
            }
        })
        .child(tag.into())
}

/// Code as a file writes it, in a quiet code pill (`CodeChip`); a value in the accent.
pub fn code_chip(text: impl Into<SharedString>, is_value: bool, theme: Theme) -> Div {
    chip_frame(is_value, theme).child(text.into())
}

/// [`code_chip`] with text to select, as a flow's steps have.
pub fn selectable_code_chip(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    is_value: bool,
    theme: Theme,
) -> Div {
    chip_frame(is_value, theme).child(SelectableText::new(id, text))
}

fn chip_frame(is_value: bool, theme: Theme) -> Div {
    div()
        .flex_none()
        .min_w_0()
        .px(Space::SM)
        .rounded(Radius::BADGE)
        .border(Stroke::HAIRLINE)
        .border_color(theme.hairline())
        .bg(theme.canvas())
        .text_color(if is_value {
            theme.glacier()
        } else {
            theme.ink_muted()
        })
        .code()
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
}
