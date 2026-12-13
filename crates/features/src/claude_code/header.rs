//! The page's header: which `claude` there is, how it signs in, and a test request.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, div};

use crampet_design_system::{
    Button, ButtonKind, PageHeader, SelectableText, StatusBadge, StatusTone, TextStyle, Theme,
    TypeStyled,
};
use crampet_engine::sign_in::AgentSignIn;
use crampet_engine::sign_in::Credential;
use crampet_workspace::settings::{AgentSignInModel, TestOutcome};

use super::method;
use crate::presentation::abbreviating_with_tilde;
use crate::window::ProjectWindow;
use crate::window::toolbar::back_link;

impl ProjectWindow {
    /// The page's header, and what the last test request came to, if one was sent.
    pub(super) fn claude_code_header(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> (PageHeader, Option<Div>) {
        let model = &self.model.agents;
        let state = model.state();
        let program = match state.map(|s| &s.claude) {
            Some(Ok(claude)) => format!(
                "claude {} · {}",
                claude.version.clone().unwrap_or_default(),
                abbreviating_with_tilde(&claude.executable)
            ),
            Some(Err(error)) => error.message.clone(),
            None => "Checking…".to_owned(),
        };
        let badge: AnyElement = match state.map(AgentSignIn::credential) {
            Some(Credential::Missing) => {
                StatusBadge::new("Not signed in", StatusTone::Attention).into_any_element()
            }
            Some(credential) => {
                StatusBadge::new(method(&credential), StatusTone::Pass).into_any_element()
            }
            None => div().into_any_element(),
        };
        let outcome = match model.test_outcome() {
            Some(TestOutcome::Passed) => Some(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.pass())
                    .child("Claude answered."),
            ),
            Some(TestOutcome::Failed(error)) => Some(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.fail())
                    .child(SelectableText::new(
                        "test-failure",
                        match &error.hint {
                            Some(hint) => format!("{}. {hint}", error.message),
                            None => error.message.clone(),
                        },
                    )),
            ),
            None => None,
        };
        let back = back_link(
            "crumb-agents",
            "Agents",
            "Back to the agents",
            theme,
            cx.listener(|window, _, _, cx| {
                window.model.agent_page = None;
                cx.notify();
            }),
        );
        let header = PageHeader::new("Claude Code", program)
            .leading(back)
            .action(badge)
            .action(
                Button::new("check-again", "Check Again")
                    .kind(ButtonKind::Ghost)
                    .on_click(cx.listener(|window, _, _, cx| {
                        window.sign_in(AgentSignInModel::begin_check_again, cx);
                    })),
            )
            .action(
                Button::new("test-request", "Send a Test Request")
                    .kind(ButtonKind::Secondary)
                    .disabled(model.is_testing() || !model.can_test())
                    .on_click(cx.listener(|window, _, _, cx| {
                        window.sign_in(AgentSignInModel::begin_test, cx);
                    })),
            );
        (header, outcome)
    }
}
