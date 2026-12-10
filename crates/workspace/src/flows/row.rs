//! `FlowRow.swift`.

use crampet_execution::RecordedResult;
use crampet_flows::{Flow, Grade};
use crampet_primitives::FlowId;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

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
    /// any case and with or without accents, as Foundation's `localizedStandardContains` (D79).
    pub(crate) fn matches(&self, search: &str) -> bool {
        let flow = &self.flow;
        let haystack = [flow.id.as_str(), &flow.name, &flow.intent]
            .into_iter()
            .chain(flow.tags.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        let haystack = folded(&haystack);
        search
            .split_whitespace()
            .all(|word| haystack.contains(&folded(word)))
    }
}

/// `text` as search compares it: case-folded in full (`ß` is `ss`, the `ﬁ` ligature `fi`) and
/// decomposed, its combining marks dropped.
fn folded(text: &str) -> String {
    caseless::default_case_fold_str(text)
        .nfd()
        .filter(|character| !is_combining_mark(*character))
        .collect()
}
