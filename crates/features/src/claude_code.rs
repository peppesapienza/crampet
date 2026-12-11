//! `ClaudeCodeView.swift`: Claude Code's page on the Agents screen (ADR-0017). The sign-in order,
//! the login's directory, the `claude` program, and the agents' variables.
//!
//! The folder and file panels (Choose…) are the platform's: crampet-app answers
//! [`ChooseConfigDirectory`] and [`ChooseClaudeProgram`].

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Window, actions, div, px};

use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, ControlSize, HairlineDivider, InspectorRow, InspectorSection,
    Page, Panel, PlatformText, Radius, SelectableText, Space, StatusBadge, StatusDot, StatusTone,
    TabPicker, TextStyle, Theme, TypeStyled, panel_end,
};
use crampet_engine::AgentSignIn;
use crampet_engine::sign_in::{AgentVariable, ApiKeySource, Credential, Login, VariableSource};
use crampet_primitives::Keyword;
use crampet_projects::config::{AgentProgram, AgentRole, Agents};
use crampet_workspace::settings::{AgentSignInModel, TestOutcome};
use crampet_workspace::step::Step;

use crate::controls::footnote;
use crate::presentation::abbreviating_with_tilde;
use crate::window::ProjectWindow;
use crampet_design_system::{checkbox, radio};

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

/// The presets the Variables tab fills the form with.
const PRESETS: [(&str, &str, &str, bool); 4] = [
    ("Anthropic API Key", "ANTHROPIC_API_KEY", "", true),
    ("Amazon Bedrock", "CLAUDE_CODE_USE_BEDROCK", "1", false),
    ("Google Vertex AI", "CLAUDE_CODE_USE_VERTEX", "1", false),
    ("Custom Base URL", "ANTHROPIC_BASE_URL", "https://", false),
];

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

fn source_title(source: VariableSource) -> &'static str {
    match source {
        VariableSource::LoginShell => "login shell",
        VariableSource::Crampet => "set here",
        VariableSource::Process => "Crampet's environment",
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
        Page::new("claude-code")
            .header(self.claude_code_header(theme, cx))
            .child(picker)
            .children(content)
            .into_any_element()
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one screen's layout, as its SwiftUI body"
    )]
    fn claude_code_header(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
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
                    .max_w(px(320.))
                    .text_style(TextStyle::Caption)
                    .text_color(theme.fail())
                    .text_right()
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
        div()
            .flex()
            .items_start()
            .gap(Space::LG)
            .w_full()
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
                            .text_style(TextStyle::Title2)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Claude Code")
                            .child(badge),
                    )
                    .child(
                        div()
                            .code()
                            .text_color(theme.ink_subtle())
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(program),
                    ),
            )
            .child(div().flex_1().min_w(Space::MD))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(Space::XS)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::SM)
                            .child(
                                Button::new("check-again", "Check Again")
                                    .kind(ButtonKind::Secondary)
                                    .on_click(cx.listener(|window, _, _, cx| {
                                        window.sign_in(AgentSignInModel::begin_check_again, cx);
                                    })),
                            )
                            .child(
                                Button::new("test-request", "Send a Test Request")
                                    .kind(ButtonKind::Secondary)
                                    .disabled(model.is_testing() || !model.can_test())
                                    .on_click(cx.listener(|window, _, _, cx| {
                                        window.sign_in(AgentSignInModel::begin_test, cx);
                                    })),
                            ),
                    )
                    .children(outcome),
            )
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one screen's layout, as its SwiftUI body"
    )]
    fn sign_in_tab(&mut self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let api_key = self.input(crate::window::inputs::Field::ApiKey, cx);
        let model = &self.model.agents;
        let state = model.state();
        let rank = state.and_then(|s| credential_rank(&s.credential()));
        let has_key = state.is_some_and(|s| s.has_stored_key);
        let saved = if has_key {
            "Saved"
        } else {
            "Pay per token, saved"
        };
        let key_detail: AnyElement =
            if let Some(problem) = state.and_then(|s| s.keychain_problem.as_ref()) {
                div()
                    .text_color(theme.fail())
                    .child(problem.message.clone())
                    .into_any_element()
            } else {
                div()
                    .child(format!("{saved} in {}", PlatformText::CURRENT.key_store))
                    .into_any_element()
            };
        let key_actions: Vec<AnyElement> = if has_key {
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
                // Return saves it, as Swift's `.onSubmit`.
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
        };
        let account_actions: Vec<AnyElement> = if model.is_signing_in() {
            let cancel = model.sign_in_cancel();
            vec![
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
            ]
        } else {
            match state.map(|s| &s.login) {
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
        };
        let order = Panel::titled("Sign-in order")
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
                key_detail,
                key_actions,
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
                    account_actions,
                    theme,
                )
                .map(panel_end),
            );
        let mut sections = vec![
            order.into_any_element(),
            self.login_directory(theme, cx).into_any_element(),
        ];
        if let Some(command) = model.login_command() {
            let copied = self.is_copied(command);
            let value = command.to_owned();
            sections.push(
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
                            .child(div().code().min_w_0().child(
                                crampet_design_system::copyable_value(
                                    "copy-login",
                                    command.to_owned(),
                                    command.to_owned(),
                                    copied,
                                    theme,
                                    cx.listener(move |window, _, _, cx| {
                                        window.copy(&value, cx);
                                    }),
                                ),
                            )),
                    )
                    .into_any_element(),
            );
        }
        sections.push(self.program_section(theme, cx).into_any_element());
        sections
    }

    /// `CLAUDE_CONFIG_DIR`: the user's own `~/.claude` by default, or a directory of its own
    /// (ADR-0017).
    fn login_directory(&self, theme: Theme, cx: &mut Context<Self>) -> Panel {
        let model = &self.model.agents;
        let directory = model.state().and_then(|s| s.config_directory.clone());
        let other = directory
            .clone()
            .or_else(|| model.isolated_config_directory());
        let other_shown = other
            .as_deref()
            .map_or_else(String::new, abbreviating_with_tilde);
        let isolated = other.clone();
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

    #[allow(
        clippy::too_many_lines,
        reason = "one screen's layout, as its SwiftUI body"
    )]
    fn variables_tab(&mut self, theme: Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use crate::window::inputs::Field;
        let name_input = self.input(Field::VariableName, cx).into_any_element();
        let is_secret =
            self.model.agents.variable_is_secret || self.model.agents.variable_must_be_secret();
        let value_field = if is_secret {
            Field::SecretValue
        } else {
            Field::VariableValue
        };
        let value_input = self.input(value_field, cx).into_any_element();
        let model = &self.model.agents;
        let state = model.state();
        let variables: Vec<AgentVariable> = state.map_or_default(|s| s.variables.clone());
        let mut sections = Vec::new();
        if let Some(Credential::CloudProvider(name)) = state.map(AgentSignIn::credential) {
            sections.push(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::SM)
                    .child(StatusDot::new("cloud-provider", StatusTone::Pass))
                    .child(
                        div()
                            .text_style(TextStyle::Callout)
                            .text_color(theme.ink_muted())
                            .child(format!(
                                "Agents use {name}. It comes before the API key and the Claude \
                                 account."
                            )),
                    )
                    .into_any_element(),
            );
        }
        let mut panel =
            Panel::titled("Variables").trailing("Passed to Claude Code for every agent turn");
        if variables.is_empty() {
            panel = panel.child(
                div()
                    .px(Space::LG)
                    .py(Space::MD)
                    .text_style(TextStyle::Callout)
                    .text_color(theme.ink_subtle())
                    .child(
                        "None yet. Your login shell's ANTHROPIC_API_KEY, Bedrock and Vertex \
                         variables show up here.",
                    ),
            );
        }
        for (index, variable) in variables.iter().enumerate() {
            panel = panel
                .child(variable_row(index, variable, theme, cx))
                .child(HairlineDivider);
        }
        let must_be_secret = model.variable_must_be_secret();
        // The value is secure when secret, as Swift's `SecureField`.
        panel = panel.child(
            div()
                .flex()
                .flex_col()
                .gap(Space::SM)
                .px(Space::LG)
                .py(Space::MD)
                .bg(theme.canvas())
                .map(panel_end)
                .child(
                    div()
                        .flex()
                        .gap(Space::SM)
                        .child(div().flex_1().child(name_input))
                        .child(div().flex_1().child(value_input)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .child(
                            div()
                                .id("variable-secret")
                                .flex()
                                .items_center()
                                .gap(Space::SM)
                                .text_style(TextStyle::Callout)
                                .when(must_be_secret, |toggle| {
                                    toggle.opacity(crampet_design_system::button::DISABLED_OPACITY)
                                })
                                .when(!must_be_secret, |toggle| {
                                    toggle.cursor_pointer().on_click(cx.listener(
                                        |window, _, _, cx| {
                                            window.model.agents.variable_is_secret =
                                                !window.model.agents.variable_is_secret;
                                            cx.notify();
                                        },
                                    ))
                                })
                                .child(checkbox(is_secret, theme))
                                .child(format!(
                                    "Secret: keep it in {}",
                                    PlatformText::CURRENT.key_store
                                )),
                        )
                        .child(div().flex_1().min_w(Space::MD))
                        .child(
                            Button::new("add-variable", "Add Variable")
                                .kind(ButtonKind::Secondary)
                                .size(ControlSize::Small)
                                .disabled(!model.can_add_variable())
                                .on_click(cx.listener(|window, _, _, cx| {
                                    if window.model.agents.can_add_variable() {
                                        window.sign_in(AgentSignInModel::begin_add_variable, cx);
                                    }
                                })),
                        ),
                ),
        );
        sections.push(panel.into_any_element());
        sections.push(
            div()
                .flex()
                .items_center()
                .gap(Space::SM)
                .child(footnote("Presets", theme))
                .children(PRESETS.iter().enumerate().map(|(index, preset)| {
                    let (title, name, value, secret) = *preset;
                    Button::new(("preset", index), title)
                        .kind(ButtonKind::Secondary)
                        .size(ControlSize::Small)
                        .on_click(cx.listener(move |window, _, _, cx| {
                            window.model.agents.prepare_variable(name, value, secret);
                            cx.notify();
                        }))
                }))
                .into_any_element(),
        );
        sections.push(
            footnote(
                format!(
                    "Your login shell's variables are read-only here: add the same name to \
                     override one. A secret's value stays in {} and never shows. From the CLI, a \
                     variable set for one command wins over all of these.",
                    PlatformText::CURRENT.key_store
                ),
                theme,
            )
            .into_any_element(),
        );
        sections
    }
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

fn variable_row(
    index: usize,
    variable: &AgentVariable,
    theme: Theme,
    cx: &mut Context<ProjectWindow>,
) -> Div {
    let name = variable.name.clone();
    let is_secret = variable.is_secret;
    let action: Option<AnyElement> = match variable.source {
        VariableSource::Crampet => Some(
            Button::new(("remove-variable", index), "Remove")
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small)
                .on_click(cx.listener(move |window, _, _, cx| {
                    let name = name.clone();
                    window.sign_in(move |model| model.begin_remove_variable(&name), cx);
                }))
                .into_any_element(),
        ),
        VariableSource::LoginShell => Some(
            Button::new(("override-variable", index), "Override")
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small)
                .on_click(cx.listener(move |window, _, _, cx| {
                    window.model.agents.prepare_variable(&name, "", is_secret);
                    cx.notify();
                }))
                .into_any_element(),
        ),
        VariableSource::Process => None,
    };
    div()
        .flex()
        .items_center()
        .gap(Space::MD)
        .px(Space::LG)
        .py(Space::SM)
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
                        .child(
                            div()
                                .code()
                                .text_color(theme.ink())
                                .child(variable.name.clone()),
                        )
                        .when(variable.is_secret, |line| {
                            line.child(StatusBadge::new("Secret", StatusTone::Neutral))
                        }),
                )
                .child(
                    div()
                        .text_style(TextStyle::Caption)
                        .text_color(theme.ink_subtle())
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(format!(
                            "{} · {}",
                            variable
                                .value
                                .clone()
                                .unwrap_or_else(|| "••••••••".to_owned()),
                            source_title(variable.source)
                        )),
                ),
        )
        .child(div().flex_1().min_w(Space::MD))
        .children(action)
}

/// The Claude Code page's inspector, as the prototype's: what agents would sign in with now, and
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
