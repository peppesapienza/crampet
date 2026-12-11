//! A tooltip: what a control does, shown after the pointer rests on it. [`crate::Button`],
//! [`crate::MenuPill`] and the like take it as `.help(…)`; [`help`] gives it to anything else.

use gpui::prelude::*;
use gpui::{AnyView, App, Context, Div, ElementId, SharedString, Stateful, Window, div, px};

use crate::ActiveTheme;
use crate::tokens::{Radius, Space, Stroke, TextStyle, TypeStyled};

/// `.tooltip(Tooltip::text("Run every flow"))` on a stateful element.
#[derive(Debug)]
pub struct Tooltip {
    text: SharedString,
}

impl Tooltip {
    pub fn text(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
        let text = text.into();
        move |_, cx| cx.new(|_| Self { text: text.clone() }).into()
    }
}

/// `content` with `text` as its tooltip.
pub fn help(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    content: impl IntoElement,
) -> Stateful<Div> {
    let text = text.into();
    div().id(id).tooltip(Tooltip::text(text)).child(content)
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        // GPUI places it under the pointer; the system's sits about as far below.
        div().pl(Space::SM).pt(Space::LG).child(
            div()
                .debug_selector(|| "tooltip".into())
                .max_w(px(320.))
                .px(Space::SM)
                .py(Space::XXS)
                .rounded(Radius::BADGE)
                .border(Stroke::HAIRLINE)
                .border_color(theme.hairline_strong())
                .bg(theme.raised())
                .shadow_md()
                .text_style(TextStyle::Subheadline)
                .text_color(theme.ink())
                .child(self.text.clone()),
        )
    }
}
