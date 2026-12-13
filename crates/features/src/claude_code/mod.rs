//! Claude Code's page on the Agents screen (ADR-0017). The sign-in order,
//! the login's directory, the `claude` program, and the agents' variables.
//!
//! The folder and file panels (Choose…) are the platform's: crampet-app answers
//! [`ChooseConfigDirectory`] and [`ChooseClaudeProgram`].

mod header;
mod login_directory;
mod order;
mod sign_in_tab;
mod variables;

use gpui::prelude::*;
use gpui::{AnyElement, Context, SharedString, Window, actions, div};

use crampet_design_system::{
    ActiveTheme, InspectorRow, InspectorSection, Page, PlatformText, TabPicker, Theme, TypeStyled,
};
use crampet_engine::sign_in::AgentSignIn;
use crampet_engine::sign_in::{ApiKeySource, Credential, Login};
use crampet_primitives::Keyword;
use crampet_projects::config::{AgentProgram, AgentRole, Agents};
use crampet_workspace::settings::AgentSignInModel;
use crampet_workspace::step::Step;

use crate::window::ProjectWindow;

actions!(
    crampet,
    [
        /// Choose… beside "Another directory": the app asks for a folder and calls
        /// `AgentSignInModel::begin_set_config_directory`.
        ChooseConfigDirectory,
        /// Choose… beside the program: the app asks for the `claude` executable and calls
        /// `AgentSignInModel::begin_set_claude_path`.
        ChooseClaudeProgram,
    ]
);

/// A credential's place in the sign-in order (ADR-0017); `None` when nothing is set up.
pub fn credential_rank(credential: &Credential) -> Option<u8> {
    match credential {
        Credential::CloudProvider(_) | Credential::ApiKey(ApiKeySource::Environment) => Some(1),
        Credential::ApiKey(ApiKeySource::Keychain) => Some(2),
        Credential::ClaudeLogin => Some(3),
        Credential::Missing => None,
    }
}

pub fn variables_summary(state: &AgentSignIn) -> String {
    let signing = state
        .cloud_provider
        .clone()
        .or_else(|| state.signing_variable.clone());
    let count = if state.variables.len() == 1 {
        "1 variable".to_owned()
    } else {
        format!("{} variables", state.variables.len())
    };
    match signing {
        Some(signing) => format!("{signing} · {count}"),
        None if state.variables.is_empty() => "None that sign in".to_owned(),
        None => format!("{count}, none that sign in"),
    }
}

pub fn account_summary(state: &AgentSignIn) -> String {
    match &state.login {
        Login::SignedIn(account) => account
            .details()
            .into_iter()
            .chain(Some(format!("in {}", state.config_directory_name())))
            .collect::<Vec<_>>()
            .join(" · "),
        Login::SignedOut => format!("Signed out of {}", state.config_directory_name()),
        Login::Unknown => "Needs Claude Code".to_owned(),
    }
}

fn method(credential: &Credential) -> String {
    match credential {
        Credential::ClaudeLogin => "Claude account".to_owned(),
        Credential::ApiKey(ApiKeySource::Environment) => "API key (environment)".to_owned(),
        Credential::ApiKey(ApiKeySource::Keychain) => {
            format!("API key ({})", PlatformText::CURRENT.key_store_name)
        }
        Credential::CloudProvider(name) => name.clone(),
        Credential::Missing => "Not signed in".to_owned(),
    }
}

/// A step of the sign-in model, applied while the window keeps it.
fn signing(step: Step<AgentSignInModel>) -> Step<ProjectWindow> {
    step.lens(|window: &mut ProjectWindow| Some(&mut window.model.agents))
}

impl ProjectWindow {
    pub(crate) fn sign_in(
        &mut self,
        intent: impl FnOnce(&mut AgentSignInModel) -> Step<AgentSignInModel>,
        cx: &mut Context<Self>,
    ) {
        let step = signing(intent(&mut self.model.agents));
        self.run(step, cx).detach();
        cx.notify();
    }

    pub(crate) fn claude_code_screen(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let tab = self.agent_tab;
        let view = cx.entity().downgrade();
        let picker = TabPicker::new("claude-code-tab", ["Sign-in", "Environment variables"])
            .selected(tab)
            .on_select(move |index, _, cx| {
                let _ = view.update(cx, |window, cx| {
                    window.agent_tab = index;
                    cx.notify();
                });
            });
        let content: Vec<AnyElement> = if tab == 0 {
            self.sign_in_tab(theme, cx)
        } else {
            self.variables_tab(theme, cx)
        };
        let (header, outcome) = self.claude_code_header(theme, cx);
        Page::new("claude-code")
            .readable()
            .header(header)
            .children(outcome)
            .child(picker)
            .children(content)
            .into_any_element()
    }
}

/// The Claude Code page's inspector: what agents would sign in with now, and
/// which roles run on it.
pub fn inspector_sections(
    agents: &Agents,
    sign_in: Option<&AgentSignIn>,
    theme: Theme,
) -> Vec<AnyElement> {
    let mut section = InspectorSection::new("In Use");
    match sign_in {
        Some(state) => {
            let credential = state.credential();
            section = section.child(InspectorRow::new("Method", method(&credential)));
            if credential == Credential::ClaudeLogin
                && let Login::SignedIn(account) = &state.login
            {
                if let Some(email) = &account.email {
                    section = section.child(InspectorRow::new("Account", email.clone()));
                }
                if let Some(plan) = &account.plan {
                    section = section.child(InspectorRow::new("Plan", plan.clone()));
                }
            }
            section = section.child(InspectorRow::new(
                "Directory",
                div().code().child(state.config_directory_name()),
            ));
        }
        None => {
            section = section.child(div().text_color(theme.ink_subtle()).child("Checking…"));
        }
    }
    let all = AgentRole::ALL.len();
    let count = AgentRole::ALL
        .iter()
        .filter(|role| agents.program(**role) == AgentProgram::Claude)
        .count();
    let roles: SharedString = if count == all {
        "all".into()
    } else if count == 0 {
        "none".into()
    } else {
        format!("{count} of {all}").into()
    };
    vec![
        section
            .child(InspectorRow::new("Runs roles", roles))
            .into_any_element(),
    ]
}
