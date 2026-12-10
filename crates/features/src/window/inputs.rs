//! The window's text inputs, where Swift bound a `TextField` to a model's string: each is an
//! entity the window keeps, made the first time its view shows. Typing writes the model's string;
//! a string the model changes (a variable added, a model saved) is written back to the input.

use std::collections::HashMap;

use gpui::{AppContext, Context, Entity, SharedString, Subscription, Task};

use crampet_design_system::{TextInput, TextInputChrome, TextInputEvent, TextStyle};
use crampet_projects::config::AgentRole;

use super::ProjectWindow;

/// Which string an input edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Field {
    FlowSearch,
    EvidenceQuery,
    VariableName,
    VariableValue,
    /// A secret variable's value: bullets, and never copied.
    SecretValue,
    /// The Claude Code API key, which never shows.
    ApiKey,
    /// The opened flow's YAML.
    FlowYaml,
    /// The model id a role is pinned to, saved on Return.
    PinnedModel(AgentRole),
    /// A step of the plan in review, by its identity.
    PlanStep(u64),
    /// The answer to the plan's question at this index.
    PlanAnswer(usize),
}

#[derive(Default)]
pub(crate) struct Inputs {
    entities: HashMap<Field, (Entity<TextInput>, Subscription)>,
    /// What each pinned-model input holds while the user types, as Swift's `@State pinnedID`.
    pub(crate) pinned: HashMap<AgentRole, String>,
    /// The saved model each `pinned` was last reset from.
    pub(crate) pinned_from: HashMap<AgentRole, Option<String>>,
    /// The YAML's check after a typing pause, restarted by each edit as `.task(id: editor.text)`.
    check: Option<Task<()>>,
}

impl std::fmt::Debug for Inputs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inputs")
            .field("fields", &self.entities.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Field {
    fn placeholder(self) -> &'static str {
        match self {
            Field::FlowSearch => "Search flows",
            Field::EvidenceQuery => "Flow, step or intent",
            Field::VariableName => "NAME",
            Field::VariableValue | Field::SecretValue => "Value",
            Field::ApiKey => "sk-ant-…",
            Field::FlowYaml => "",
            Field::PinnedModel(_) => "claude-opus-5-5",
            Field::PlanStep(_) => "What the step does",
            Field::PlanAnswer(_) => "Your answer",
        }
    }

    fn is_code(self) -> bool {
        matches!(self, Field::VariableName | Field::PinnedModel(_))
    }

    /// The model's string, `None` while its model isn't there.
    fn read(self, window: &mut ProjectWindow) -> Option<String> {
        let model = &mut window.model;
        match self {
            Field::FlowSearch => model.flows.as_ref().map(|flows| flows.search_text.clone()),
            Field::EvidenceQuery => model.evidence().map(|evidence| evidence.query.clone()),
            Field::VariableName => Some(model.agents.variable_name.clone()),
            Field::VariableValue | Field::SecretValue => Some(model.agents.variable_value.clone()),
            Field::ApiKey => Some(model.agents.api_key_draft.clone()),
            Field::FlowYaml => {
                let flows = model.flows.as_mut()?;
                let id = flows.opened_flow.clone()?;
                flows.editor(&id).map(|editor| editor.text.clone())
            }
            Field::PinnedModel(role) => window.inputs.pinned.get(&role).cloned(),
            Field::PlanStep(id) => {
                let steps = &window.author.plan_edit.steps;
                steps.iter().find(|s| s.id == id).map(|s| s.text.clone())
            }
            Field::PlanAnswer(index) => {
                let question = plan_question(window, index)?;
                Some(
                    window
                        .author
                        .plan_edit
                        .answers
                        .get(&question)
                        .cloned()
                        .unwrap_or_default(),
                )
            }
        }
    }

    fn write(self, window: &mut ProjectWindow, text: &str) {
        let model = &mut window.model;
        match self {
            Field::FlowSearch => {
                if let Some(flows) = model.flows.as_mut() {
                    text.clone_into(&mut flows.search_text);
                }
            }
            Field::EvidenceQuery => {
                if let Some(evidence) = model.evidence_mut() {
                    text.clone_into(&mut evidence.query);
                }
            }
            Field::VariableName => text.clone_into(&mut model.agents.variable_name),
            Field::VariableValue | Field::SecretValue => {
                text.clone_into(&mut model.agents.variable_value);
            }
            Field::ApiKey => text.clone_into(&mut model.agents.api_key_draft),
            Field::FlowYaml => {
                let Some(flows) = model.flows.as_mut() else {
                    return;
                };
                let Some(id) = flows.opened_flow.clone() else {
                    return;
                };
                if let Some(editor) = flows.editor(&id) {
                    text.clone_into(&mut editor.text);
                }
            }
            Field::PinnedModel(role) => {
                window.inputs.pinned.insert(role, text.to_owned());
            }
            Field::PlanStep(id) => {
                let steps = &mut window.author.plan_edit.steps;
                if let Some(step) = steps.iter_mut().find(|s| s.id == id) {
                    text.clone_into(&mut step.text);
                }
            }
            Field::PlanAnswer(index) => {
                if let Some(question) = plan_question(window, index) {
                    window
                        .author
                        .plan_edit
                        .answers
                        .insert(question, text.to_owned());
                }
            }
        }
    }
}

/// The text of the plan's question at `index`, which its answer is kept by.
fn plan_question(window: &ProjectWindow, index: usize) -> Option<String> {
    let plan = window.model.authoring.state().plan.as_ref()?;
    plan.questions.get(index).map(|q| q.text.clone())
}

impl Inputs {
    /// Drops the inputs of `fields`, as their views leave for good.
    pub(crate) fn forget(&mut self, fields: impl Fn(&Field) -> bool) {
        self.entities.retain(|field, _| !fields(field));
    }
}

impl ProjectWindow {
    /// `field`'s input, made the first time, holding the model's string.
    pub(crate) fn input(&mut self, field: Field, cx: &mut Context<Self>) -> Entity<TextInput> {
        let text = field.read(self).unwrap_or_default();
        if let Some((input, _)) = self.inputs.entities.get(&field) {
            let input = input.clone();
            if input.read(cx).text() != text {
                input.update(cx, |input, cx| input.set_text(&text, cx));
            }
            return input;
        }
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx).placeholder(SharedString::from(field.placeholder()));
            input = match field {
                Field::SecretValue | Field::ApiKey => input.secure(),
                // `TextEditor` in a panel surface: the editor draws no chrome of its own.
                // `TextField(axis: .vertical)`: it grows with what's typed.
                Field::PlanStep(_) => input.multi_line(1..=8),
                Field::FlowYaml => input
                    .multi_line(1..=usize::MAX)
                    .chrome(TextInputChrome::Plain)
                    .code_style(TextStyle::Body)
                    .highlighter(crampet_design_system::code::yaml_syntax::highlights),
                _ if field.is_code() => input.code_style(TextStyle::Callout),
                _ => input,
            };
            input.set_text(&text, cx);
            input
        });
        let subscription = cx.subscribe(&input, move |window, input, event, cx| {
            match event {
                TextInputEvent::Changed => {
                    let text = input.read(cx).text().to_owned();
                    field.write(window, &text);
                    if field == Field::FlowYaml {
                        window.check_after_editing(cx);
                    }
                }
                TextInputEvent::Submitted => window.submit(field, cx),
            }
            cx.notify();
        });
        self.inputs
            .entities
            .insert(field, (input.clone(), subscription));
        input
    }

    /// Return in an input, as Swift's `.onSubmit`.
    fn submit(&mut self, field: Field, cx: &mut Context<Self>) {
        match field {
            Field::PinnedModel(role) => {
                let id = self
                    .inputs
                    .pinned
                    .get(&role)
                    .map_or("", |id| id.trim())
                    .to_owned();
                if !id.is_empty() {
                    self.pinning.remove(&role);
                    let program = self
                        .model
                        .project()
                        .and_then(|p| p.config.agents().get(role).program);
                    self.set_agent(role, program, Some(&id), cx);
                }
            }
            Field::ApiKey => {
                if self.model.agents.can_save_api_key() {
                    self.sign_in(
                        crampet_workspace::settings::AgentSignInModel::begin_save_api_key,
                        cx,
                    );
                }
            }
            Field::VariableName | Field::VariableValue | Field::SecretValue => {
                if self.model.agents.can_add_variable() {
                    self.sign_in(
                        crampet_workspace::settings::AgentSignInModel::begin_add_variable,
                        cx,
                    );
                }
            }
            Field::FlowSearch
            | Field::EvidenceQuery
            | Field::FlowYaml
            | Field::PlanStep(_)
            | Field::PlanAnswer(_) => {}
        }
    }

    /// `.task(id: editor.text) { await editor.checkAfterEditing() }`: each edit restarts it.
    fn check_after_editing(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self
            .model
            .flows
            .as_ref()
            .and_then(|flows| flows.opened_flow.clone())
        else {
            return;
        };
        let step = self
            .model
            .flows_step(|flows| flows.begin_check_after_editing(&id));
        let step = step.lens(|window: &mut Self| Some(&mut window.model));
        self.inputs.check = Some(self.run(step, cx));
    }
}
