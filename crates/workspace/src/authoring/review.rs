//! `SynthesisReview.swift`.

use crampet_flows::{Flow, FlowDiff, Step};
use crampet_primitives::Keyword;

/// What the Synthesiser pass changed in the draft written from the walk, for the person to read
/// before the flow is verified and saved: its steps by id (the pass keeps ids, `ReviewPatch`),
/// and the text's lines.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SynthesisReview {
    /// In the reviewed flow's order, a removed step where it was.
    pub changes: Vec<Change>,
    /// The flow's own fields the pass changed: `name`, `intent`.
    pub flow_fields: Vec<String>,
    pub diff: FlowDiff,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ChangeKind {
    /// Only a check can be added.
    Added,
    /// A detour the Operator took, pruned.
    Removed,
    /// `fields` by their key in a flow file: `intent`, `optional`, `note`, `timeoutMs`, and the
    /// action's own key for its target.
    Changed { fields: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Change {
    pub id: String,
    pub kind: ChangeKind,
    /// The step's intent: the reviewed one, or the removed step's.
    pub intent: String,
    /// The intent it had, when the pass rewrote it.
    pub was: Option<String>,
    /// The action's key in a flow file: `tapOn`, `assertVisible`.
    pub action: String,
}

impl Change {
    fn new(step: &Step, kind: ChangeKind, was: Option<String>) -> Self {
        Self {
            id: step.id.as_str().to_owned(),
            kind,
            intent: step.intent.clone(),
            was,
            action: step.action.kind().as_str().to_owned(),
        }
    }
}

impl SynthesisReview {
    /// Between two canonical texts; by line alone when either doesn't read as a flow.
    pub fn new(deterministic: &str, reviewed: &str) -> Self {
        let diff = FlowDiff::of_texts(deterministic, reviewed, FlowDiff::DEFAULT_CONTEXT);
        let (Ok(before), Ok(after)) = (
            Flow::parse(deterministic, None),
            Flow::parse(reviewed, None),
        ) else {
            return Self {
                changes: Vec::new(),
                flow_fields: Vec::new(),
                diff,
            };
        };
        let flow_fields = [
            (before.name != after.name).then_some("name"),
            (before.intent != after.intent).then_some("intent"),
        ]
        .into_iter()
        .flatten()
        .map(str::to_owned)
        .collect();
        // The pass doesn't reorder the steps it keeps, so the two lists merge in one walk.
        let mut changes = Vec::new();
        let mut unread = before.steps.iter();
        for step in &after.steps {
            let Some(old) = before.step(step.id.as_str()) else {
                changes.push(Change::new(step, ChangeKind::Added, None));
                continue;
            };
            for next in unread.by_ref() {
                if next.id == step.id {
                    break;
                }
                changes.push(Change::new(next, ChangeKind::Removed, None));
            }
            let fields = changed_fields(step, old);
            if !fields.is_empty() {
                let was = (old.intent != step.intent).then(|| old.intent.clone());
                changes.push(Change::new(step, ChangeKind::Changed { fields }, was));
            }
        }
        changes.extend(unread.map(|step| Change::new(step, ChangeKind::Removed, None)));
        Self {
            changes,
            flow_fields,
            diff,
        }
    }

    /// Whether the pass kept the draft as it was.
    pub fn is_empty(&self) -> bool {
        self.diff.is_empty()
    }

    pub fn added(&self) -> usize {
        self.count(|kind| *kind == ChangeKind::Added)
    }

    pub fn removed(&self) -> usize {
        self.count(|kind| *kind == ChangeKind::Removed)
    }

    pub fn changed(&self) -> usize {
        self.count(|kind| matches!(kind, ChangeKind::Changed { .. }))
    }

    fn count(&self, kind: impl Fn(&ChangeKind) -> bool) -> usize {
        self.changes.iter().filter(|c| kind(&c.kind)).count()
    }
}

fn changed_fields(step: &Step, old: &Step) -> Vec<String> {
    [
        (step.intent != old.intent).then_some("intent"),
        (step.action != old.action).then(|| step.action.kind().as_str()),
        (step.is_optional != old.is_optional).then_some("optional"),
        (step.timeout != old.timeout).then_some("timeoutMs"),
        (step.is_locked != old.is_locked).then_some("locked"),
        (step.note != old.note).then_some("note"),
    ]
    .into_iter()
    .flatten()
    .map(str::to_owned)
    .collect()
}
