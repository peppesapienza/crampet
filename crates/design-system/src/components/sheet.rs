//! `.sheet`: the content in a raised panel over a scrim, centred on the window.

use gpui::prelude::*;
use gpui::{AnyElement, ElementId, Hsla, deferred, div};

use crate::Theme;
use crate::tokens::{Radius, Stroke};

/// Drawn after the rest of the window, so it's on top and takes the clicks.
pub fn sheet(id: impl Into<ElementId>, content: impl IntoElement, theme: Theme) -> AnyElement {
    deferred(
        div()
            .id(id)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(scrim(theme))
            .occlude()
            .child(
                div()
                    .rounded(Radius::SHEET)
                    .border(Stroke::HAIRLINE)
                    .border_color(theme.hairline_strong())
                    .bg(theme.canvas())
                    .shadow_lg()
                    .overflow_hidden()
                    .child(content),
            ),
    )
    .with_priority(1)
    .into_any_element()
}

/// The canvas darkened and see-through, as the window dims behind a sheet.
pub fn scrim(theme: Theme) -> Hsla {
    let mut color = theme.canvas();
    color.l *= 0.2;
    color.a = 0.45;
    color
}
