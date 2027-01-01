//! The Agents screen (#197). The coding agents this machine can run, then
//! which agent and model each of the project's roles uses. Signing in is this machine's; the
//! roles are the project's `crampet.yaml`, shared with the team and CI.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Window, div, px};

use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, HairlineDivider, InspectorRow, InspectorSection, Page, PageHeader, Panel,
    PlatformText, Radius, SelectableText, Space, StatusBadge, StatusTone, Stroke, TextStyle, Theme,
    TypeStyled,
};
use crampet_engine::sign_in::AgentSignIn;
use crampet_engine::sign_in::{ApiKeySource, Credential, Login};
use crampet_primitives::Keyword;
use crampet_projects::config::{Agent, AgentProgram, AgentRole, Agents};
use crampet_workspace::window::AgentPage;

use crate::controls::footnote;
use crate::window::ProjectWindow;
use crampet_design_system::{MenuItem, MenuPill, column, help, table_header, table_row};

const AGENT_COLUMN: f32 = 140.;
const MODEL_COLUMN: f32 = 200.;

/// The aliases a role's model can follow, as the latest of a family (D12).
const ALIASES: [(&str, &str); 3] = [
    ("sonnet", "Sonnet · latest"),
    ("opus", "Opus · latest"),
    ("haiku", "Haiku · latest"),
];

pub fn role_title(role: AgentRole) -> &'static str {
    match role {
        AgentRole::Planner => "Planner",
        AgentRole::Operator => "Operator",
        AgentRole::Synthesizer => "Synthesizer",
        AgentRole::Triage => "Triage",
        AgentRole::Healer => "Healer",
    }
}

pub fn role_purpose(role: AgentRole) -> &'static str {
    match role {
        AgentRole::Planner => "Turns a journey into a plan",
        AgentRole::Operator => "Drives the app on the simulator",
        AgentRole::Synthesizer => "Reviews the flow made from a recording",
        AgentRole::Triage => "Explains why a run failed",
        AgentRole::Healer => "Proposes a verified fix",
    }
}

pub fn program_title(program: AgentProgram) -> &'static str {
    match program {
        AgentProgram::Claude => "Claude Code",
    }
}

/// What the role's model picker shows: the default, an alias, or a pinned id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelChoice {
    Standard,
    Alias(&'static str),
    Pinned,
}

/// The choice `agent`'s model makes, `pinning` while the user is typing an id.
pub fn model_choice(agent: &Agent, pinning: bool) -> ModelChoice {
    let alias = ALIASES
        .iter()
        .find(|(alias, _)| agent.model.as_deref() == Some(*alias));
    if pinning || (agent.model.is_some() && alias.is_none()) {
        return ModelChoice::Pinned;
    }
    alias.map_or(ModelChoice::Standard, |(alias, _)| {
        ModelChoice::Alias(alias)
    })
}

fn model_title(choice: &ModelChoice) -> &'static str {
    match choice {
        ModelChoice::Standard => "Default · Sonnet",
        ModelChoice::Alias(alias) => ALIASES
            .iter()
            .find(|(a, _)| a == alias)
            .map_or("Default · Sonnet", |(_, title)| title),
        ModelChoice::Pinned => "Pin a Model ID…",
    }
}

/// Claude Code's row detail: whether it's ready and as whom.
pub fn program_detail(state: Option<&AgentSignIn>) -> String {
    let Some(state) = state else {
        return "Checking…".to_owned();
    };
    match state.credential() {
        Credential::ClaudeLogin => match &state.login {
            Login::SignedIn(account) => account
                .details()
                .into_iter()
                .chain(Some(state.config_directory_name()))
                .collect::<Vec<_>>()
                .join(" · "),
            _ => "Claude account".to_owned(),
        },
        Credential::ApiKey(ApiKeySource::Environment) => {
            "ANTHROPIC_API_KEY from the environment".to_owned()
        }
        Credential::ApiKey(ApiKeySource::Keychain) => {
            format!("API key in {}", PlatformText::CURRENT.key_store)
        }
        Credential::CloudProvider(name) => name,
        Credential::Missing => "Installed. Sign in to use it.".to_owned(),
    }
}

impl ProjectWindow {
    #[expect(clippy::too_many_lines, reason = "one screen's layout")]
    pub(crate) fn agents_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // In place rather than pushed, as a flow's page: the breadcrumbs lead back (D56).
        if self.model.agent_page == Some(AgentPage::ClaudeCode) {
            return self.claude_code_screen(window, cx);
        }
        let theme = cx.theme();
        let state = self.model.agents.state();
        let ready = state.map(|s| s.credential() != Credential::Missing);
        let programs = Panel::titled("Agent programs")
            .child(
                table_row("claude-code-row", theme)
                    .px(Space::LG)
                    .py(Space::MD)
                    .child(program_tile("C", theme))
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
                                    .child(div().text_color(theme.ink()).child("Claude Code"))
                                    .children(ready.map(|ready| {
                                        if ready {
                                            StatusBadge::new("Ready", StatusTone::Pass)
                                        } else {
                                            StatusBadge::new("Not signed in", StatusTone::Attention)
                                        }
                                    })),
                            )
                            .child(footnote(program_detail(state), theme)),
                    )
                    .child(div().flex_1().min_w(Space::MD))
                    .child(StatusBadge::new("Default", StatusTone::Agent))
                    .child(
                        Icon::ChevronRight
                            .image()
                            .size(px(12.))
                            .color(theme.ink_subtle()),
                    )
                    .on_click(cx.listener(|window, _, _, cx| {
                        window.model.agent_page = Some(AgentPage::ClaudeCode);
                        cx.notify();
                    })),
            )
            .child(HairlineDivider)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::MD)
                    .px(Space::LG)
                    .py(Space::MD)
                    .opacity(0.7)
                    .child(program_tile("+", theme))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(Space::XXS)
                            .child(div().text_color(theme.ink_muted()).child("More agents"))
                            .child(footnote(
                                "Codex and others, once Crampet can run them",
                                theme,
                            )),
                    )
                    .child(div().flex_1().min_w(Space::MD))
                    .child(footnote("Later", theme)),
            );
        let mut page = Page::new("agents")
            .readable()
            .header(PageHeader::new(
                "Agents",
                "The coding agents that author and heal flows. Runs never use one.",
            ))
            .child(programs);
        if let Some(project) = self.model.project() {
            let agents = project.config.agents().clone();
            let mut roles = Panel::titled("By role")
                .trailing("Saved to crampet.yaml, shared with your team and CI")
                .child(
                    table_header(theme)
                        .px(Space::LG)
                        .font_weight(gpui::FontWeight::NORMAL)
                        .child(div().flex_1().child("Role"))
                        .child(column(AGENT_COLUMN).child("Agent"))
                        .child(column(MODEL_COLUMN).child("Model")),
                );
            for role in AgentRole::ALL.iter().copied() {
                roles = roles
                    .child(HairlineDivider)
                    .child(self.role_row(role, &agents, theme, cx));
            }
            page = page.child(roles).child(footnote(
                "\"Latest\" follows new releases of the family (D12); each session's log \
                 records the exact model. Saving rewrites crampet.yaml in canonical form, \
                 without its comments.",
                theme,
            ));
        }
        page.into_any_element()
    }

    /// A role, its agent (only Claude Code until #198) and its model: an alias of the latest of
    /// a family, or a pinned id (D12).
    fn role_row(
        &mut self,
        role: AgentRole,
        agents: &Agents,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let agent = agents.get(role);
        let pinning = self.pinning.contains(&role);
        let choice = model_choice(&agent, pinning);
        let program = agents.get(role).program;
        let open = self.menu == Some(crate::window::Menu::Model(role));
        let mut items = Vec::new();
        if open {
            let set = move |model: Option<&'static str>| cx_listener_set(role, program, model);
            items.push(MenuItem::new(
                "Default · Sonnet",
                choice == ModelChoice::Standard,
                cx.listener(set(None)),
            ));
            for (alias, title) in ALIASES {
                items.push(MenuItem::new(
                    title,
                    choice == ModelChoice::Alias(alias),
                    cx.listener(set(Some(alias))),
                ));
            }
            items.push(
                MenuItem::new(
                    "Pin a Model ID…",
                    choice == ModelChoice::Pinned,
                    cx.listener(move |window: &mut Self, _, _, cx| {
                        window.pinning.insert(role);
                        window.menu = None;
                        cx.notify();
                    }),
                )
                .separated(),
            );
        }
        let pinned_id = if choice == ModelChoice::Pinned
            && !ALIASES
                .iter()
                .any(|(a, _)| agent.model.as_deref() == Some(*a))
        {
            agent.model.clone().unwrap_or_default()
        } else {
            String::new()
        };
        // The input is reset whenever the role's saved model changes, the first render included.
        if self.inputs.pinned_from.get(&role) != Some(&agent.model) {
            self.inputs.pinned_from.insert(role, agent.model);
            self.inputs.pinned.insert(role, pinned_id);
        }
        let pinned_input = (choice == ModelChoice::Pinned)
            .then(|| self.input(crate::window::inputs::Field::PinnedModel(role), cx));
        div()
            .flex()
            .items_start()
            .gap(Space::MD)
            .px(Space::LG)
            .py(Space::MD)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::XXS)
                    .flex_1()
                    .child(div().text_color(theme.ink()).child(role_title(role)))
                    .child(footnote(role_purpose(role), theme)),
            )
            .child(
                column(AGENT_COLUMN).child(
                    div()
                        .opacity(crampet_design_system::button::DISABLED_OPACITY)
                        .child(
                            MenuPill::new(("agent", role as usize), "", "Claude Code")
                                .help("Codex joins with #198"),
                        ),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::XS)
                    .flex_none()
                    .w(px(MODEL_COLUMN))
                    .child(
                        MenuPill::new(("model", role as usize), "", model_title(&choice))
                            .open(open, items)
                            .on_toggle(cx.listener(move |window, _, _, cx| {
                                window.toggle_menu(crate::window::Menu::Model(role), cx);
                            })),
                    )
                    .children(pinned_input.map(|input| {
                        help(("pinned", role as usize), "Press Return to save", input)
                    })),
            )
    }
}

/// A model picker's choice: saves the role's model in `crampet.yaml`.
fn cx_listener_set(
    role: AgentRole,
    program: Option<AgentProgram>,
    model: Option<&'static str>,
) -> impl Fn(&mut ProjectWindow, &gpui::ClickEvent, &mut Window, &mut Context<ProjectWindow>) + 'static
{
    move |window, _, _, cx| {
        window.pinning.remove(&role);
        window.menu = None;
        window.set_agent(role, program, model, cx);
    }
}

fn program_tile(initial: &'static str, theme: Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded(Radius::GROUP)
        .border(Stroke::HAIRLINE)
        .border_color(theme.hairline_strong())
        .bg(theme.raised())
        .text_style(TextStyle::Headline)
        .text_color(theme.ink())
        .child(initial)
}

/// The Agents screen's inspector: who runs the roles, the `agents:` section a
/// change saves, and what differs between agents.
pub fn inspector_sections(
    agents: &Agents,
    sign_in: Option<&AgentSignIn>,
    theme: Theme,
) -> Vec<AnyElement> {
    let changed = AgentRole::ALL
        .iter()
        .filter(|role| agents.get(**role) != role.default_agent())
        .count();
    // Claude Code is the only agent until #198.
    let ready = usize::from(sign_in.is_some_and(|s| s.credential() != Credential::Missing));
    let yaml = agents.yaml();
    let yaml = yaml.trim_matches('\n');
    let yaml = if yaml.is_empty() {
        "# no agents: section\n# every role uses Claude Code\n# on sonnet (latest)".to_owned()
    } else {
        yaml.to_owned()
    };
    vec![
        InspectorSection::new("Agents")
            .child(InspectorRow::new(
                "Default",
                program_title(agents.default_program),
            ))
            .child(InspectorRow::new("Roles changed", changed.to_string()))
            .child(InspectorRow::new(
                "Ready",
                format!("{ready} of {}", AgentProgram::ALL.len()),
            ))
            .into_any_element(),
        InspectorSection::new("crampet.yaml")
            .child(
                div()
                    .w_full()
                    .px(Space::MD)
                    .py(Space::SM)
                    .rounded(Radius::GROUP)
                    .border(Stroke::HAIRLINE)
                    .border_color(theme.hairline())
                    .bg(theme.canvas())
                    .code_style(TextStyle::Caption)
                    .text_color(theme.ink_muted())
                    .child(SelectableText::new("agents-yaml", yaml)),
            )
            .footer(
                "Only what differs from the defaults is written. Commit it like any other change.",
            )
            .into_any_element(),
        InspectorSection::new("How They Differ")
            .child(div().text_color(theme.ink_subtle()).child(
                "Every agent drives the device through the same Crampet tools and gets the same \
                 prompts. Only the program, its sign-in and its variables differ.",
            ))
            .child(div().text_color(theme.ink_subtle()).child(
                "A role whose agent isn't signed in can't start: its sessions say which agent to \
                 set up.",
            ))
            .into_any_element(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(model: Option<&str>) -> Agent {
        Agent {
            model: model.map(str::to_owned),
            ..AgentRole::Planner.default_agent()
        }
    }

    #[test]
    fn a_models_choice_is_its_alias_or_a_pinned_id() {
        // When / Then none, an alias, a full id or a typed one
        assert_eq!(model_choice(&agent(None), false), ModelChoice::Standard);
        assert_eq!(
            model_choice(&agent(Some("opus")), false),
            ModelChoice::Alias("opus")
        );
        assert_eq!(
            model_choice(&agent(Some("claude-opus-5-5")), false),
            ModelChoice::Pinned
        );
        assert_eq!(model_choice(&agent(None), true), ModelChoice::Pinned);
    }
}
