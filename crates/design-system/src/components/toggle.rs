//! A checkbox's box and a radio button, as `.toggleStyle(.checkbox)` and a radio group's
//! `Picker` draw them. The caller lays out the label and takes the click.

use gpui::prelude::*;
use gpui::{Div, FontWeight, div, px};

use crate::tokens::{Radius, Stroke};
use crate::{Icon, Theme};

pub fn checkbox(checked: bool, theme: Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(14.))
        .rounded(Radius::BADGE)
        .border(Stroke::HAIRLINE)
        .text_size(px(10.))
        .font_weight(FontWeight::BOLD)
        .map(|check| {
            if checked {
                check
                    .bg(theme.primary_action())
                    .border_color(theme.primary_action())
                    .child(
                        Icon::Check
                            .image()
                            .size(px(10.))
                            .color(theme.primary_action_ink()),
                    )
            } else {
                check
                    .bg(theme.surface())
                    .border_color(theme.hairline_strong())
            }
        })
}

pub fn radio(selected: bool, theme: Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(14.))
        .rounded_full()
        .border(Stroke::HAIRLINE)
        .map(|button| {
            if selected {
                button
                    .bg(theme.primary_action())
                    .border_color(theme.primary_action())
                    .child(
                        div()
                            .size(px(6.))
                            .rounded_full()
                            .bg(theme.primary_action_ink()),
                    )
            } else {
                button
                    .bg(theme.surface())
                    .border_color(theme.hairline_strong())
            }
        })
}
