//! Every `Template` a flow resolves, so a run can check the variables it needs before it starts
//! (docs/04-flow-format.md, Variables) rather than at the step that uses one.

use std::collections::BTreeSet;

use crampet_primitives::Keyword;

use crate::app_launch::AppLaunch;
use crate::flow::{Flow, Preconditions};
use crate::selector::ElementSelector;
use crate::step::{Action, Target};
use crate::template::{Part, Template, Variable};

impl Preconditions {
    pub fn templates(&self) -> Vec<&Template> {
        self.launch_app
            .as_ref()
            .map_or_else(Vec::new, AppLaunch::templates)
    }
}

impl Action {
    /// The templates the step resolves, in its own flow's variables: for `runFlow`, the values it
    /// passes, not the called flow's templates.
    pub fn templates(&self) -> Vec<&Template> {
        match self {
            Action::LaunchApp(launch) => launch.templates(),
            Action::TapOn(target) => target.templates(),
            Action::InputText(input) => {
                let mut templates = input
                    .target
                    .as_ref()
                    .map_or_else(Vec::new, Target::templates);
                templates.push(&input.text);
                templates
            }
            Action::HideKeyboard | Action::HandleAlert(_) => Vec::new(),
            Action::ScrollUntilVisible(scroll) => scroll.target.templates(),
            Action::WaitFor(wait) => wait.selector.templates(),
            Action::AssertVisible(selector) | Action::AssertNotVisible(selector) => {
                selector.templates()
            }
            Action::AssertText(assertion) => {
                let mut templates = assertion.selector.templates();
                templates.extend(assertion.expected.template());
                templates
            }
            // A `BTreeMap` iterates in key order, as Swift sorts them.
            Action::RunFlow(call) => call.vars.values().collect(),
        }
    }
}

impl AppLaunch {
    pub(crate) fn templates(&self) -> Vec<&Template> {
        self.arguments
            .iter()
            .chain(self.environment.values())
            .collect()
    }
}

impl Target {
    pub(crate) fn templates(&self) -> Vec<&Template> {
        std::iter::once(&self.selector)
            .chain(&self.fallbacks)
            .flat_map(ElementSelector::templates)
            .collect()
    }
}

impl ElementSelector {
    /// The templates of its text keys and of the selectors it's relative to (relations sorted by
    /// keyword, as Swift sorts them).
    pub(crate) fn templates(&self) -> Vec<&Template> {
        let mut templates: Vec<&Template> =
            self.text_matches().filter_map(|m| m.template()).collect();
        let mut relations: Vec<_> = self.relations.iter().collect();
        relations.sort_by_key(|(relation, _)| relation.as_str());
        for (_, anchor) in relations {
            templates.extend(anchor.templates());
        }
        templates
    }
}

impl Flow {
    /// The `${vars.…}` names its own preconditions and steps use, sorted, each once; not those of
    /// the flows it calls, which get them through `runFlow`'s values or their own environment.
    pub fn value_names(&self) -> Vec<String> {
        self.variable_names(|variable| match variable {
            Variable::Value(name) => Some(name),
            _ => None,
        })
    }

    /// The `${secrets.…}` names its own preconditions and steps use, as `value_names`.
    pub fn secret_names(&self) -> Vec<String> {
        self.variable_names(|variable| match variable {
            Variable::Secret(name) => Some(name),
            _ => None,
        })
    }

    fn variable_names(&self, name: impl Fn(&Variable) -> Option<&String>) -> Vec<String> {
        let templates = self
            .preconditions
            .templates()
            .into_iter()
            .chain(self.steps.iter().flat_map(|step| step.action.templates()));
        let names: BTreeSet<String> = templates
            .flat_map(|template| &template.parts)
            .filter_map(|part| match part {
                Part::Variable(variable) => name(variable).cloned(),
                Part::Literal(_) => None,
            })
            .collect();
        names.into_iter().collect()
    }
}
