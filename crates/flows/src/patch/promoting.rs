//! The operation that promotes a fallback (docs/07-healing.md, Selector drift).

use crampet_primitives::Keyword;
use crampet_yaml::Value;

use super::{Operation, Pointer};
use crate::flow::Flow;
use crate::format::FILE;
use crate::step::StepId;

impl Operation {
    /// Makes fallback `index` of the step `id` its selector, and the selector it had its last
    /// fallback. One operation for both, as a heal's patch has few. `None` when `flow` has no such
    /// fallback.
    pub fn promoting(flow: &Flow, id: &StepId, index: usize) -> Option<Operation> {
        let action = &flow.step(id.as_str())?.action;
        if index >= action.target()?.fallbacks.len() {
            return None;
        }
        let kind = action.kind().as_str();
        // The flow's own text always reads.
        let Value::Mapping(mut document) = FILE.value(&flow.yaml(), None).ok()? else {
            return None;
        };
        let Value::List(steps) = document.remove("steps")? else {
            return None;
        };
        let mut body = steps.into_iter().find_map(|step| match step {
            Value::Mapping(mut step)
                if matches!(step.get("id"), Some(Value::String(found)) if *found == id.0) =>
            {
                step.remove(kind)
            }
            _ => None,
        })?;
        let Value::Mapping(target) = &mut body else {
            return None;
        };
        let selector = target.remove("selector")?;
        let Value::List(fallbacks) = target.get_mut("fallbacks")? else {
            return None;
        };
        let promoted = fallbacks.remove(index);
        fallbacks.push(selector);
        target.insert("selector".to_owned(), promoted);
        Some(Operation::Replace(
            Pointer::step(id.as_str(), &[kind]),
            body,
        ))
    }
}
