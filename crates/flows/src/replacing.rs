//! Copies with some fields swapped, and the first field two values differ in. Comparing a copy to
//! another value tells whether anything else differs, so a field added later is covered without
//! anyone extending a list (boundary 6). Keep the field-by-field rebuilds here, one per type.

use crampet_primitives::{CrampetError, Keyword};

use crate::flow::Flow;
use crate::step::{Action, InputText, ScrollUntilVisible, Step, Target};

impl Step {
    /// This step with `intent`, `action`, `is_optional` and `note` swapped, the rest kept.
    pub fn replacing(
        &self,
        intent: String,
        action: Action,
        is_optional: bool,
        note: Option<String>,
    ) -> Result<Step, CrampetError> {
        Step::with(
            self.id.clone(),
            intent,
            action,
            is_optional,
            self.timeout,
            self.is_locked,
            note,
        )
    }

    /// This step with `action` swapped, every other field kept.
    pub fn replacing_action(&self, action: Action) -> Result<Step, CrampetError> {
        self.replacing(
            self.intent.clone(),
            action,
            self.is_optional,
            self.note.clone(),
        )
    }

    /// The key in a flow file of the first field besides `id` that differs in `other` and isn't
    /// in `ignoring`, for error messages; the action's kind when no other does.
    pub fn first_difference(&self, other: &Step, ignoring: &[&str]) -> &'static str {
        let fields = [
            ("intent", self.intent == other.intent),
            ("optional", self.is_optional == other.is_optional),
            ("timeoutMs", self.timeout == other.timeout),
            ("locked", self.is_locked == other.is_locked),
            ("note", self.note == other.note),
        ];
        fields
            .into_iter()
            .find(|(key, same)| !same && !ignoring.contains(key))
            .map_or(self.action.kind().as_str(), |(key, _)| key)
    }
}

impl Action {
    /// This action acting on `target` instead, when it acts on one; otherwise itself. Comparing
    /// the result tells whether anything but the target differs.
    #[must_use]
    pub fn replacing_target(&self, target: Option<Target>) -> Action {
        let Some(target) = target else {
            return self.clone();
        };
        if self.target().is_none() {
            return self.clone();
        }
        match self {
            Action::TapOn(_) => Action::TapOn(target),
            Action::InputText(input) => {
                Action::InputText(InputText::new(Some(target), input.text.clone(), input.mode))
            }
            Action::ScrollUntilVisible(scroll) => {
                // Can't fail: `max_scrolls` is the valid one it has.
                ScrollUntilVisible::new(target, scroll.direction, scroll.max_scrolls)
                    .map_or_else(|_| self.clone(), Action::ScrollUntilVisible)
            }
            _ => self.clone(),
        }
    }
}

impl Flow {
    /// This flow with `name`, `intent` and `steps` swapped, the rest kept.
    pub fn replacing(
        &self,
        name: String,
        intent: String,
        steps: Vec<Step>,
    ) -> Result<Flow, CrampetError> {
        Flow::with(
            self.id.clone(),
            name,
            intent,
            self.tags.clone(),
            self.environments.clone(),
            self.preconditions.clone(),
            steps,
        )
    }

    /// This flow with `steps` swapped, every other field kept.
    pub fn replacing_steps(&self, steps: Vec<Step>) -> Result<Flow, CrampetError> {
        self.replacing(self.name.clone(), self.intent.clone(), steps)
    }

    /// The key in a flow file of the first of its own fields that differs in `other` and isn't
    /// in `ignoring`, for error messages; `steps` when no other does.
    pub fn first_difference(&self, other: &Flow, ignoring: &[&str]) -> &'static str {
        let fields = [
            ("id", self.id == other.id),
            ("name", self.name == other.name),
            ("intent", self.intent == other.intent),
            ("tags", self.tags == other.tags),
            ("env", self.environments == other.environments),
            ("preconditions", self.preconditions == other.preconditions),
        ];
        fields
            .into_iter()
            .find(|(key, same)| !same && !ignoring.contains(key))
            .map_or("steps", |(key, _)| key)
    }
}
