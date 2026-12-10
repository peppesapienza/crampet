//! `CrampetTextFieldStyle.swift` and `FocusOutline.swift`: a field's chrome. Focus shows as a
//! glacier ring, the accent's job (docs/09-macos-app.md).
//!
//! GPUI has no text field (spike 10): typing is the M7 text-input widget's (D76). This draws the
//! field around a value or its placeholder, in each state, so that widget only adds editing.

use gpui::prelude::*;
use gpui::{App, Div, Hsla, Pixels, SharedString, Window, div, px, transparent_black};

use crate::styles::button::DISABLED_OPACITY;
use crate::tokens::{Radius, Space, Stroke, TextStyle, TypeStyled, wash};
use crate::{ActiveTheme, Theme};

/// A step taller than a regular button (28), as the prototype's fields are.
pub const FIELD_HEIGHT: Pixels = px(30.);

/// A field's outline: a hairline at rest, the glacier border and its wash ring once focused. Every
/// field draws its focus through this. `content` is the field; the ring sits outside it.
pub fn focus_outline(content: Div, focused: bool, radius: Pixels, theme: &Theme) -> Div {
    let (border, ring) = focus_colors(focused, theme);
    div()
        .rounded(radius + Stroke::FOCUS_RING)
        .border(Stroke::FOCUS_RING)
        .border_color(ring)
        .child(
            content
                .rounded(radius)
                .border(Stroke::HAIRLINE)
                .border_color(border),
        )
}

/// The border and the ring around it.
pub fn focus_colors(focused: bool, theme: &Theme) -> (Hsla, Hsla) {
    if focused {
        (theme.glacier(), wash(theme.glacier()))
    } else {
        (theme.hairline_strong(), transparent_black())
    }
}

#[derive(Debug, IntoElement)]
pub struct TextField {
    placeholder: SharedString,
    value: SharedString,
    focused: bool,
    enabled: bool,
}

impl TextField {
    pub fn new(placeholder: impl Into<SharedString>) -> Self {
        Self {
            placeholder: placeholder.into(),
            value: SharedString::default(),
            focused: false,
            enabled: true,
        }
    }

    #[must_use]
    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = value.into();
        self
    }

    #[must_use]
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.enabled = !disabled;
        self
    }
}

impl RenderOnce for TextField {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let empty = self.value.is_empty();
        let field = div()
            .flex()
            .items_center()
            .min_h(FIELD_HEIGHT)
            .px(Space::MD)
            .bg(theme.canvas())
            .text_style(TextStyle::Body)
            .text_color(if empty {
                theme.ink_subtle()
            } else {
                theme.ink()
            })
            .child(if empty { self.placeholder } else { self.value });
        focus_outline(field, self.focused, Radius::CONTROL, &theme)
            .when(!self.enabled, |field| field.opacity(DISABLED_OPACITY))
    }
}
