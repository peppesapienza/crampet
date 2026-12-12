//! Where the Claude login lives: `CLAUDE_CONFIG_DIR`.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, div};

use crampet_design_system::{
    Button, ButtonKind, ControlSize, HairlineDivider, Panel, PlatformText, Space, TextStyle, Theme,
    TypeStyled, panel_end, radio,
};

use super::ChooseConfigDirectory;
use crate::controls::footnote;
use crate::presentation::abbreviating_with_tilde;
use crate::window::ProjectWindow;

impl ProjectWindow {
    /// `CLAUDE_CONFIG_DIR`: the user's own `~/.claude` by default, or a directory of its own
    /// (ADR-0017).
    pub(super) fn login_directory(&self, theme: Theme, cx: &mut Context<Self>) -> Panel {
        let model = &self.model.agents;
        let directory = model.state().and_then(|s| s.config_directory.clone());
        let other = directory
            .clone()
            .or_else(|| model.isolated_config_directory());
        let other_shown = other
            .as_deref()
            .map_or_else(String::new, abbreviating_with_tilde);
        let isolated = other;
        Panel::titled("Claude login")
            .trailing(div().code().child("CLAUDE_CONFIG_DIR"))
            .child(
                directory_choice(
                    "directory-own",
                    directory.is_none(),
                    div()
                        .flex()
                        .gap(Space::SM)
                        .child("My Claude Code login")
                        .child(div().text_color(theme.ink_subtle()).child("~/.claude")),
                    div().child(
                        "The login from `claude auth login`. Your hooks, CLAUDE.md, settings and \
                         plugins load into Crampet's agents too.",
                    ),
                    footnote("Default", theme).into_any_element(),
                    theme,
                )
                .on_click(cx.listener(|window, _, _, cx| {
                    window.sign_in(|model| model.begin_set_config_directory(None), cx);
                })),
            )
            .child(HairlineDivider)
            .child(
                directory_choice(
                    "directory-other",
                    directory.is_some(),
                    div().child("Another directory"),
                    div()
                        .flex()
                        .flex_col()
                        .gap(Space::XXS)
                        .child(
                            div()
                                .code_style(TextStyle::Caption)
                                .text_color(if directory.is_none() {
                                    theme.ink_subtle()
                                } else {
                                    theme.ink()
                                })
                                .child(other_shown),
                        )
                        .child(format!(
                            "Its own login, with none of your setup: agents behave the same on \
                             {}.",
                            PlatformText::CURRENT.every_computer
                        )),
                    Button::new("choose-directory", "Choose…")
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(ChooseConfigDirectory), cx);
                        })
                        .into_any_element(),
                    theme,
                )
                .map(panel_end)
                .on_click(cx.listener(move |window, _, _, cx| {
                    let chosen = isolated.clone();
                    window.sign_in(
                        move |model| model.begin_set_config_directory(chosen.as_deref()),
                        cx,
                    );
                })),
            )
    }
}

fn directory_choice(
    id: &'static str,
    selected: bool,
    title: Div,
    detail: Div,
    accessory: AnyElement,
    theme: Theme,
) -> gpui::Stateful<Div> {
    let mut tint = theme.glacier();
    tint.a = 0.08;
    div()
        .id(id)
        .flex()
        .items_start()
        .gap(Space::MD)
        .px(Space::LG)
        .py(Space::MD)
        .cursor_pointer()
        .when(selected, |row| row.bg(tint))
        .child(div().pt(Space::XXS).child(radio(selected, theme)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(Space::XXS)
                .flex_1()
                .min_w_0()
                .child(title.text_color(theme.ink()))
                .child(
                    detail
                        .text_style(TextStyle::Caption)
                        .text_color(theme.ink_subtle()),
                ),
        )
        .child(accessory)
}
