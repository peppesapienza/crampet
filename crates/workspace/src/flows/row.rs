//! `FlowRow.swift`.

use crampet_execution::RecordedResult;
use crampet_flows::{Flow, Grade};
use crampet_primitives::FlowId;

use super::StepRow;

/// One flow in the Flows table: what its columns show.
#[derive(Debug, Clone, PartialEq)]
pub struct FlowRow {
    pub flow: Flow,
    /// Its latest recorded result; `None` when it never ran.
    pub last_result: Option<RecordedResult>,
    /// Its steps as the structured view shows them, made once as the table reloads.
    pub steps: Vec<StepRow>,
}

impl FlowRow {
    pub fn new(flow: Flow, last_result: Option<RecordedResult>) -> Self {
        let steps = flow.steps.iter().map(StepRow::new).collect();
        Self {
            flow,
            last_result,
            steps,
        }
    }

    pub fn id(&self) -> &FlowId {
        &self.flow.id
    }

    pub fn step_count(&self) -> usize {
        self.steps.len()
    }

    pub fn worst_grade(&self) -> Option<Grade> {
        self.flow.weakest_selector_grade()
    }

    /// Whether the flow, its id or its tags match what the search field holds: every word, in
    /// any case (Foundation's `localizedStandardContains`, without its diacritic folding).
    pub(crate) fn matches(&self, search: &str) -> bool {
        let flow = &self.flow;
        let haystack = [flow.id.as_str(), &flow.name, &flow.intent]
            .into_iter()
            .chain(flow.tags.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join("\n")
            .to_lowercase();
        search
            .split_whitespace()
            .all(|word| haystack.contains(&word.to_lowercase()))
    }
}
