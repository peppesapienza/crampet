//! What the Planner proposes and the human edits and approves.

use std::collections::HashSet;
use std::hash::Hash;

use crampet_primitives::{CrampetError, FlowId};

use crate::planner::PlanRequest;
use crate::{invalid, is_blank};

/// What the Planner proposes and the human edits and approves before exploration
/// (docs/06-agents.md §1). An edit replaces the whole plan (D52).
///
/// Invariants, checked by `new`: at least one intent; no blank intent, name, question or answer;
/// no reused flow, variable, secret or question twice (an intent can repeat: "Tap Next" twice).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Plan {
    /// The journey's steps, in order, after the reused flows.
    pub intents: Vec<String>,
    /// Flows that run deterministically, in order, before the Operator starts (`auth.login`).
    pub reused_flows: Vec<FlowId>,
    /// Names of the `${vars.…}` and `${secrets.…}` the journey needs, never values.
    pub vars: Vec<String>,
    pub secrets: Vec<String>,
    pub open_questions: Vec<Question>,
}

/// Something the Planner couldn't decide alone ("Which test user signs in?"). The human answers
/// it in plan review, and the Operator gets the answer with the plan.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Question {
    pub text: String,
    pub answer: Option<String>,
}

impl Question {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            answer: None,
        }
    }

    pub fn answered(text: impl Into<String>, answer: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            answer: Some(answer.into()),
        }
    }
}

impl Plan {
    /// A plan with only `intents`; the rest through `with`.
    pub fn new(intents: &[&str]) -> Result<Self, CrampetError> {
        Self::with(
            intents.iter().map(|&intent| intent.to_owned()).collect(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    }

    /// `INVALID_ARGS` when an invariant doesn't hold.
    pub fn with(
        intents: Vec<String>,
        reused_flows: Vec<FlowId>,
        vars: Vec<String>,
        secrets: Vec<String>,
        open_questions: Vec<Question>,
    ) -> Result<Self, CrampetError> {
        if intents.is_empty() {
            return Err(invalid("A plan needs at least one intent"));
        }
        let questions: Vec<&str> = open_questions.iter().map(|q| q.text.as_str()).collect();
        let answers: Vec<&str> = open_questions
            .iter()
            .filter_map(|q| q.answer.as_deref())
            .collect();
        let texts: [(&str, Vec<&str>); 5] = [
            ("intent", intents.iter().map(String::as_str).collect()),
            ("var", vars.iter().map(String::as_str).collect()),
            ("secret", secrets.iter().map(String::as_str).collect()),
            ("question", questions.clone()),
            ("answer", answers),
        ];
        for (kind, list) in texts {
            if list.iter().any(|text| is_blank(text)) {
                return Err(invalid(format!("A plan has an empty {kind}")));
            }
        }
        let unique: [(&str, Vec<&str>); 4] = [
            (
                "reused flow",
                reused_flows.iter().map(|flow| flow.0.as_str()).collect(),
            ),
            ("var", vars.iter().map(String::as_str).collect()),
            ("secret", secrets.iter().map(String::as_str).collect()),
            ("question", questions),
        ];
        for (kind, list) in unique {
            if let Some(duplicate) = first_duplicate(&list) {
                return Err(invalid(format!(
                    "The {kind} `{duplicate}` is in the plan twice"
                )));
            }
        }
        Ok(Self {
            intents,
            reused_flows,
            vars,
            secrets,
            open_questions,
        })
    }

    pub fn unanswered_questions(&self) -> Vec<&Question> {
        self.open_questions
            .iter()
            .filter(|question| question.answer.is_none())
            .collect()
    }

    /// Approval waits for every open question's answer.
    pub(crate) fn check_approvable(&self) -> Result<(), CrampetError> {
        match self.unanswered_questions().first() {
            Some(question) => Err(invalid(format!("The plan asks “{}”", question.text))
                .with_hint("Answer its open questions, then approve it.")),
            None => Ok(()),
        }
    }

    /// A plan may use only what the project has: its flows and the variable and secret names its
    /// environments declare.
    pub fn check(&self, request: &PlanRequest) -> Result<(), CrampetError> {
        self.check_reused(&request.flows.iter().map(|flow| flow.id.clone()).collect())?;
        if let Some(name) = self.vars.iter().find(|name| !request.vars.contains(name)) {
            return Err(invalid(format!(
                "The plan uses the variable `{name}`, which the project lacks"
            )));
        }
        if let Some(name) = self
            .secrets
            .iter()
            .find(|name| !request.secrets.contains(name))
        {
            return Err(invalid(format!(
                "The plan uses the secret `{name}`, which the project lacks"
            )));
        }
        Ok(())
    }

    /// A plan may reuse only the project's flows.
    pub(crate) fn check_reused(&self, flows: &HashSet<FlowId>) -> Result<(), CrampetError> {
        match self.reused_flows.iter().find(|flow| !flows.contains(flow)) {
            Some(unknown) => Err(invalid(format!(
                "The plan reuses `{unknown}`, which the project lacks"
            ))),
            None => Ok(()),
        }
    }
}

fn first_duplicate<T: Eq + Hash + Copy>(items: &[T]) -> Option<T> {
    let mut seen = HashSet::new();
    items.iter().copied().find(|item| !seen.insert(*item))
}
