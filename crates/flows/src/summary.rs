use crampet_primitives::FlowId;

/// What a list of a project's flows shows of each, and what the planner reads to reuse one
/// (docs/03-domain-model.md, Authoring): its header, without its steps.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FlowSummary {
    pub id: FlowId,
    pub name: String,
    pub intent: String,
    pub tags: Vec<String>,
    /// The environments it's restricted to (D41); empty for any.
    pub environments: Vec<String>,
    pub path: String,
}
