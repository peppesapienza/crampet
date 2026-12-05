//! The Flows context (core domain): the `Flow` aggregate, selectors and their grades, `FlowPatch`,
//! the YAML codec and canonical writer (the flow file is this context's published language), the
//! coverage lint and the `FlowRepository` port. Maestro export comes in M5. See
//! docs/04-flow-format.md.
//!
//! Ported from `packages/core/Sources/Flows` (#275). The canonical writer's output is a contract
//! (O4, 13 §2): every flow in the repo reads and is written back byte for byte (`tests/golden.rs`).

mod app_launch;
mod diff;
mod flow;
mod format;
mod patch;
mod reading;
mod selector;
mod step;
mod template;
mod templates;
mod writing;

pub use app_launch::AppLaunch;
pub use diff::{FlowDiff, Hunk, Line};
pub use flow::{Flow, Preconditions, SystemPrompts};
pub use patch::{FlowPatch, Operation, Pointer};
pub use selector::{ElementSelector, Grade, Relation, SelectorKeys, TextMatch};
pub use step::{
    Action, AlertResponse, AssertText, Direction, InputText, Kind, Mode, RunFlow,
    ScrollUntilVisible, Step, StepId, Target, WaitFor, WaitState,
};
pub use template::{Part, Template, Variable};
