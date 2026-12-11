//! A table panel's rows: a header, rows raised on hover (`TableRowButtonStyle`), and columns of
//! a fixed width.

use gpui::prelude::*;
use gpui::{Div, ElementId, Stateful, div, px};

use crate::Theme;
use crate::tokens::{Height, Space, TextStyle, TypeStyled};

pub fn table_row(id: impl Into<ElementId>, theme: Theme) -> Stateful<Div> {
    let raised = theme.raised();
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(Space::MD)
        .w_full()
        .px(Space::LG)
        .min_h(Height::ROW)
        .cursor_pointer()
        .hover(move |row| row.bg(raised))
}

pub fn table_header(theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::MD)
        .w_full()
        .px(Space::LG)
        .h(Height::ROW)
        .text_style(TextStyle::Caption)
        .text_color(theme.ink_subtle())
        .whitespace_nowrap()
}

pub fn column(width: f32) -> Div {
    div().flex_none().w(px(width)).overflow_hidden()
}
