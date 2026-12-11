//! `CrampetTextFieldStyle.swift` and `FocusOutline.swift`: a field's chrome. Focus shows as a
//! glacier ring, the accent's job (docs/09-macos-app.md).
//!
//! GPUI has no text field (spike 10): typing is the M7 text-input widget's (D76). This draws the
//! field around a value or its placeholder, in each state, so that widget only adds editing.

use gpui::prelude::*;
use gpui::{App, Div, Pixels, SharedString, Window, div, px};

use crate::styles::button::DISABLED_OPACITY;
use crate::tokens::{Radius, Space, Stroke, TextStyle, TypeStyled};
use crate::{ActiveTheme, Theme};

/// As tall as a regular button, so the two line up in a bar.
pub const FIELD_HEIGHT: Pixels = px(26.);

/// A field's outline: a hairline at rest, the accent once focused. Every field draws its focus
/// through this, and nothing outside its edge, so fields align with what's beside them.
pub fn focus_outline(content: Div, focused: bool, radius: Pixels, theme: &Theme) -> Div {
    content
        .rounded(radius)
        .border(Stroke::HAIRLINE)
        .border_color(if focused {
            theme.glacier()
        } else {
            theme.hairline_strong()
        })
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
            .px(Space::SM)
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
