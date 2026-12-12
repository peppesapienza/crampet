//! The Sign-in tab: the sign-in order, the login's directory, the Terminal command and the program.

use gpui::prelude::*;
use gpui::{AnyElement, Context, div};

use crampet_design_system::{
    Button, ButtonKind, ControlSize, Panel, Space, TextStyle, Theme, TypeStyled, copyable_value,
};

use super::ChooseClaudeProgram;
use crate::window::ProjectWindow;
use crate::window::inputs::Field;

impl ProjectWindow {
    pub(super) fn sign_in_tab(&mut self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let api_key = self.input(Field::ApiKey, cx).into_any_element();
        let mut sections = vec![
            self.sign_in_order(api_key, theme, cx).into_any_element(),
            self.login_directory(theme, cx).into_any_element(),
        ];
        if let Some(command) = self.model.agents.login_command() {
            sections.push(self.terminal_panel(command, theme, cx).into_any_element());
        }
        sections.push(self.program_section(theme, cx).into_any_element());
        sections
    }

    /// The sign-in command to run in a terminal instead.
    fn terminal_panel(&self, command: &str, theme: Theme, cx: &mut Context<Self>) -> Panel {
        let copied = self.is_copied(command);
        let value = command.to_owned();
        Panel::titled("From Terminal")
            .trailing("Crampet notices a sign-in made there")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::MD)
                    .px(Space::LG)
                    .py(Space::MD)
                    .child(div().text_color(theme.ink_subtle()).child("›_"))
                    .child(div().code().min_w_0().child(copyable_value(
                        "copy-login",
                        command.to_owned(),
                        command.to_owned(),
                        copied,
                        theme,
                        cx.listener(move |window, _, _, cx| {
                            window.copy(&value, cx);
                        }),
                    ))),
            )
    }

    /// Which `claude` agents run: the one on `PATH`, or a chosen one.
    fn program_section(&self, theme: Theme, cx: &mut Context<Self>) -> Panel {
        let path = self
            .model
            .agents
            .state()
            .and_then(|s| s.claude_path.clone());
        Panel::titled("Program").child(
            div()
                .flex()
                .items_center()
                .gap(Space::MD)
                .px(Space::LG)
                .py(Space::MD)
                .child(
                    div()
                        .min_w_0()
                        .text_style(TextStyle::Callout)
                        .text_color(theme.ink_muted())
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(path.as_ref().map_or_else(
                            || "The claude found on PATH".to_owned(),
                            |p| p.display().to_string(),
                        )),
                )
                .child(div().flex_1().min_w(Space::MD))
                .child(
                    Button::new("choose-program", "Choose…")
                        .kind(ButtonKind::Secondary)
                        .size(ControlSize::Small)
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(ChooseClaudeProgram), cx);
                        }),
                )
                .when(path.is_some(), |row| {
                    row.child(
                        Button::new("use-path", "Use PATH")
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small)
                            .on_click(cx.listener(|window, _, _, cx| {
                                window.sign_in(|model| model.begin_set_claude_path(None), cx);
                            })),
                    )
                }),
        )
    }
}
