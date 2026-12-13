//! The sign-in order's panel (ADR-0017): variables, an API key, the Claude account.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, div, px};

use crampet_design_system::{
    Button, ButtonKind, ControlSize, HairlineDivider, Panel, PlatformText, Radius, Space,
    StatusBadge, StatusTone, TextStyle, Theme, TypeStyled, panel_end,
};
use crampet_engine::sign_in::AgentSignIn;
use crampet_engine::sign_in::Login;
use crampet_workspace::settings::AgentSignInModel;

use super::{account_summary, credential_rank, variables_summary};
use crate::window::ProjectWindow;

impl ProjectWindow {
    pub(super) fn sign_in_order(
        &self,
        api_key: AnyElement,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Panel {
        let state = self.model.agents.state();
        let rank = state.and_then(|s| credential_rank(&s.credential()));
        Panel::titled("Sign-in order")
            .trailing("The first one set up is used")
            .child(order_row(
                1,
                rank,
                "Environment variables",
                div()
                    .child(state.map_or_else(|| " ".to_owned(), variables_summary))
                    .into_any_element(),
                vec![
                    Button::new("edit-variables", "Edit Variables…")
                        .kind(ButtonKind::Secondary)
                        .size(ControlSize::Small)
                        .on_click(cx.listener(|window, _, _, cx| {
                            window.agent_tab = 1;
                            cx.notify();
                        }))
                        .into_any_element(),
                ],
                theme,
            ))
            .child(HairlineDivider)
            .child(order_row(
                2,
                rank,
                "API key",
                key_detail(state, theme),
                self.key_actions(api_key, cx),
                theme,
            ))
            .child(HairlineDivider)
            .child(
                order_row(
                    3,
                    rank,
                    "Claude account",
                    div()
                        .child(state.map_or_else(|| " ".to_owned(), account_summary))
                        .into_any_element(),
                    self.account_actions(theme, cx),
                    theme,
                )
                .map(panel_end),
            )
    }

    /// Remove for a stored key; otherwise a field for one and Save.
    fn key_actions(&self, api_key: AnyElement, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let model = &self.model.agents;
        if model.state().is_some_and(|s| s.has_stored_key) {
            vec![
                Button::new("remove-key", "Remove")
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small)
                    .on_click(cx.listener(|window, _, _, cx| {
                        window.sign_in(AgentSignInModel::begin_remove_api_key, cx);
                    }))
                    .into_any_element(),
            ]
        } else {
            vec![
                // Return saves it.
                div().w(px(180.)).child(api_key).into_any_element(),
                Button::new("save-key", "Save")
                    .kind(ButtonKind::Secondary)
                    .size(ControlSize::Small)
                    .disabled(!model.can_save_api_key())
                    .on_click(cx.listener(|window, _, _, cx| {
                        window.sign_in(AgentSignInModel::begin_save_api_key, cx);
                    }))
                    .into_any_element(),
            ]
        }
    }

    /// Cancel while a sign-in is under way, otherwise signing in or out.
    fn account_actions(&self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let model = &self.model.agents;
        if model.is_signing_in() {
            let cancel = model.sign_in_cancel();
            return vec![
                div()
                    .text_style(TextStyle::Callout)
                    .text_color(theme.ink_muted())
                    .child("Finish in your browser")
                    .into_any_element(),
                Button::new("cancel-sign-in", "Cancel")
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small)
                    .on_click(move |_, _, _| cancel.cancel())
                    .into_any_element(),
            ];
        }
        match model.state().map(|s| &s.login) {
            // A login that has expired still reads as signed in (ADR-0012), so it can be
            // redone.
            Some(Login::SignedIn(_)) => vec![
                Button::new("sign-in-again", "Sign In Again…")
                    .kind(ButtonKind::Secondary)
                    .size(ControlSize::Small)
                    .on_click(cx.listener(|window, _, _, cx| {
                        window.sign_in(AgentSignInModel::begin_sign_in_with_claude, cx);
                    }))
                    .into_any_element(),
                Button::new("sign-out", "Sign Out")
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small)
                    .on_click(cx.listener(|window, _, _, cx| {
                        window.sign_in(AgentSignInModel::begin_sign_out_of_claude, cx);
                    }))
                    .into_any_element(),
            ],
            Some(Login::SignedOut) => vec![
                Button::new("sign-in", "Sign In with Claude…")
                    .kind(ButtonKind::Primary)
                    .size(ControlSize::Small)
                    .on_click(cx.listener(|window, _, _, cx| {
                        window.sign_in(AgentSignInModel::begin_sign_in_with_claude, cx);
                    }))
                    .into_any_element(),
            ],
            _ => Vec::new(),
        }
    }
}

/// Where the API key is kept, or why the keychain can't be read.
fn key_detail(state: Option<&AgentSignIn>, theme: Theme) -> AnyElement {
    if let Some(problem) = state.and_then(|s| s.keychain_problem.as_ref()) {
        return div()
            .text_color(theme.fail())
            .child(problem.message.clone())
            .into_any_element();
    }
    let saved = if state.is_some_and(|s| s.has_stored_key) {
        "Saved"
    } else {
        "Pay per token, saved"
    };
    div()
        .child(format!("{saved} in {}", PlatformText::CURRENT.key_store))
        .into_any_element()
}

/// One step of the sign-in order: its rank, what it is, how it stands, and its actions. The step
/// in use is marked; the ones after it are dimmed, since they aren't used.
fn order_row(
    rank: u8,
    in_use: Option<u8>,
    title: &'static str,
    detail: AnyElement,
    actions: Vec<AnyElement>,
    theme: Theme,
) -> Div {
    let is_in_use = in_use == Some(rank);
    let mut tint = theme.pass();
    tint.a = 0.14;
    let mut row_tint = theme.pass();
    row_tint.a = 0.06;
    div()
        .flex()
        .items_center()
        .gap(Space::MD)
        .px(Space::LG)
        .py(Space::MD)
        .when(is_in_use, |row| row.bg(row_tint))
        .when(in_use.is_some_and(|used| rank > used), |row| {
            row.opacity(0.55)
        })
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(20.))
                .rounded(Radius::BADGE)
                .bg(if is_in_use { tint } else { theme.raised() })
                .code_style(TextStyle::Caption)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if is_in_use {
                    theme.pass()
                } else {
                    theme.ink_subtle()
                })
                .child(rank.to_string()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(Space::XXS)
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .child(div().text_color(theme.ink()).child(title))
                        .when(is_in_use, |line| {
                            line.child(StatusBadge::new("In use", StatusTone::Pass))
                        }),
                )
                .child(
                    div()
                        .text_style(TextStyle::Caption)
                        .text_color(theme.ink_subtle())
                        .child(detail),
                ),
        )
        .child(div().flex_1().min_w(Space::MD))
        .child(div().flex().items_center().gap(Space::SM).children(actions))
}
