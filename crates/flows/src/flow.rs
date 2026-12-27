//! The `Flow` aggregate.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Keyword, Permission, permission};

use crate::app_launch::AppLaunch;
use crate::selector::Grade;
use crate::step::{Action, RunFlow, Step, keywords};

/// A deterministic test of one user journey: the aggregate of the Flows context, read from and
/// written to `.crampet/flows/**/<name>.flow.yaml` (docs/04-flow-format.md).
///
/// Invariants, checked by `new`: at least one step, unique step ids, tags and environments, and a
/// well-formed id.
#[derive(Debug, Clone, PartialEq)]
pub struct Flow {
    pub id: FlowId,
    pub name: String,
    /// The user journey it tests: the original prompt, refined.
    pub intent: String,
    /// For selecting flows (`crampet run --tag smoke`).
    pub tags: Vec<String>,
    /// The environments it runs in, as `crampet.yaml` declares them (D41); empty means any.
    pub environments: Vec<String>,
    pub preconditions: Preconditions,
    pub steps: Vec<Step>,
}

impl Flow {
    /// The format version this Crampet reads and writes. `0` is unstable (D17).
    pub const FORMAT_VERSION: i64 = 0;
    /// How a flow file's name ends: `.crampet/flows/**/<name>.flow.yaml`.
    pub const FILE_EXTENSION: &'static str = ".flow.yaml";

    /// A flow with no tags, environments or preconditions.
    pub fn new(id: &str, name: &str, intent: &str, steps: Vec<Step>) -> Result<Self, CrampetError> {
        Self::with(
            FlowId::new(id),
            name.to_owned(),
            intent.to_owned(),
            Vec::new(),
            Vec::new(),
            Preconditions::default(),
            steps,
        )
    }

    /// `FLOW_INVALID` when an invariant doesn't hold.
    pub fn with(
        id: FlowId,
        name: String,
        intent: String,
        tags: Vec<String>,
        environments: Vec<String>,
        preconditions: Preconditions,
        steps: Vec<Step>,
    ) -> Result<Self, CrampetError> {
        if !id.is_well_formed() {
            return Err(
                flow_invalid(format!("`{id}` isn't a valid flow id")).with_hint(
                    "Use dot-separated names of letters, digits, `-` and `_`, e.g. auth.login",
                ),
            );
        }
        if name.chars().all(char::is_whitespace) {
            return Err(flow_invalid("A flow needs a `name`"));
        }
        if intent.chars().all(char::is_whitespace) {
            return Err(flow_invalid("A flow needs an `intent`"));
        }
        if steps.is_empty() {
            return Err(flow_invalid("A flow needs at least one step"));
        }
        if let Some(duplicate) = first_duplicate(steps.iter().map(|step| &step.id)) {
            return Err(flow_invalid(format!("Two steps have the id `{duplicate}`")));
        }
        for (list, key) in [(&tags, "tags"), (&environments, "env")] {
            if let Some(duplicate) = first_duplicate(list.iter()) {
                return Err(flow_invalid(format!("`{duplicate}` is in `{key}` twice")));
            }
            if list
                .iter()
                .any(|entry| entry.chars().all(char::is_whitespace))
            {
                return Err(flow_invalid(format!("`{key}` has an empty entry")));
            }
        }
        Ok(Self {
            id,
            name,
            intent,
            tags,
            environments,
            preconditions,
            steps,
        })
    }

    /// The step with this id.
    pub fn step(&self, id: &str) -> Option<&Step> {
        self.steps.iter().find(|step| step.id.as_str() == id)
    }

    /// The weakest grade among its steps' selectors (selector debt, docs/04-flow-format.md);
    /// `None` when no step finds an element.
    pub fn weakest_selector_grade(&self) -> Option<Grade> {
        self.steps.iter().filter_map(Step::grade).max()
    }

    /// Its `runFlow` steps' calls, in step order.
    pub fn calls(&self) -> impl Iterator<Item = &RunFlow> {
        self.steps.iter().filter_map(|step| match &step.action {
            Action::RunFlow(call) => Some(call),
            _ => None,
        })
    }
}

/// What must hold before the first step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Preconditions {
    /// Launch the app this way before the first step; `None` leaves launching to the steps.
    pub launch_app: Option<AppLaunch>,
    /// Set before launch, so their prompts don't appear (D15).
    pub permissions: HashMap<Permission, permission::State>,
    /// Whether the OS's own prompts that Crampet can prevent are prevented (D28). `None` says
    /// nothing: a top-level flow prevents them, a called flow keeps its caller's choice.
    pub system_prompts: Option<SystemPrompts>,
}

impl Preconditions {
    pub fn is_empty(&self) -> bool {
        self.launch_app.is_none() && self.permissions.is_empty() && self.system_prompts.is_none()
    }

    /// Whether the app starts with none of its data.
    pub fn clears_state(&self) -> bool {
        self.launch_app
            .as_ref()
            .is_some_and(|launch| launch.clear_state)
    }
}

/// The OS's own prompts that no journey asks for, which Crampet can stop from showing: iOS's
/// "Save Password?" after a sign-in, for now (D28). Permission prompts are `permissions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SystemPrompts {
    /// Switch them off, so they never interrupt a step.
    Prevent,
    /// Let them show; the flow answers them with `handleAlert` steps.
    Show,
}

keywords!(SystemPrompts { Prevent => "prevent", Show => "show" });

#[track_caller]
pub(crate) fn flow_invalid(message: impl Into<String>) -> CrampetError {
    CrampetError::new(Code::FlowInvalid, message)
}

/// The first element that appears a second time.
pub(crate) fn first_duplicate<T: Eq + Hash + Copy>(
    items: impl IntoIterator<Item = T>,
) -> Option<T> {
    let mut seen = HashSet::new();
    items.into_iter().find(|item| !seen.insert(*item))
}
