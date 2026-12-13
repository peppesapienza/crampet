//! The Environment variables tab: the agents' variables, a form for one more, and presets.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, div};

use crampet_design_system::{
    Button, ButtonKind, ControlSize, HairlineDivider, Panel, PlatformText, Space, StatusBadge,
    StatusDot, StatusTone, TextStyle, Theme, TypeStyled, checkbox, panel_end,
};
use crampet_engine::sign_in::AgentSignIn;
use crampet_engine::sign_in::{AgentVariable, Credential, VariableSource};
use crampet_workspace::settings::AgentSignInModel;

use crate::controls::footnote;
use crate::window::ProjectWindow;
use crate::window::inputs::Field;

/// The presets the Variables tab fills the form with.
const PRESETS: [(&str, &str, &str, bool); 4] = [
    ("Anthropic API Key", "ANTHROPIC_API_KEY", "", true),
    ("Amazon Bedrock", "CLAUDE_CODE_USE_BEDROCK", "1", false),
    ("Google Vertex AI", "CLAUDE_CODE_USE_VERTEX", "1", false),
    ("Custom Base URL", "ANTHROPIC_BASE_URL", "https://", false),
];

fn source_title(source: VariableSource) -> &'static str {
    match source {
        VariableSource::LoginShell => "login shell",
        VariableSource::Crampet => "set here",
        VariableSource::Process => "Crampet's environment",
    }
}

impl ProjectWindow {
    pub(super) fn variables_tab(
        &mut self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let name_input = self.input(Field::VariableName, cx).into_any_element();
        let is_secret =
            self.model.agents.variable_is_secret || self.model.agents.variable_must_be_secret();
        let value_field = if is_secret {
            Field::SecretValue
        } else {
            Field::VariableValue
        };
        let value_input = self.input(value_field, cx).into_any_element();
        let mut sections = Vec::new();
        if let Some(Credential::CloudProvider(name)) =
            self.model.agents.state().map(AgentSignIn::credential)
        {
            sections.push(cloud_provider_note(&name, theme).into_any_element());
        }
        let form = self.variable_form(name_input, value_input, is_secret, theme, cx);
        sections.push(self.variables_panel(form, theme, cx).into_any_element());
        sections.push(preset_row(theme, cx).into_any_element());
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

    /// Each variable, then the form that adds one.
    fn variables_panel(&self, form: Div, theme: Theme, cx: &mut Context<Self>) -> Panel {
        let state = self.model.agents.state();
        let variables: Vec<AgentVariable> = state.map_or_default(|s| s.variables.clone());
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
        panel.child(form)
    }

    /// Name, value, whether it's a secret, and Add Variable. The value is hidden when secret.
    fn variable_form(
        &self,
        name_input: AnyElement,
        value_input: AnyElement,
        is_secret: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let model = &self.model.agents;
        let must_be_secret = model.variable_must_be_secret();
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
                    .child(secret_toggle(is_secret, must_be_secret, theme, cx))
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
            )
    }
}

/// The secret checkbox, held on when the variable's name says it is one.
fn secret_toggle(
    is_secret: bool,
    must_be_secret: bool,
    theme: Theme,
    cx: &mut Context<ProjectWindow>,
) -> gpui::Stateful<Div> {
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
            toggle
                .cursor_pointer()
                .on_click(cx.listener(|window, _, _, cx| {
                    window.model.agents.variable_is_secret =
                        !window.model.agents.variable_is_secret;
                    cx.notify();
                }))
        })
        .child(checkbox(is_secret, theme))
        .child(format!(
            "Secret: keep it in {}",
            PlatformText::CURRENT.key_store
        ))
}

/// That a cloud provider's variable decides how agents sign in.
fn cloud_provider_note(name: &str, theme: Theme) -> Div {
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
                    "Agents use {name}. It comes before the API key and the Claude account."
                )),
        )
}

fn preset_row(theme: Theme, cx: &mut Context<ProjectWindow>) -> Div {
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
