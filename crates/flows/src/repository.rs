use std::future::Future;

use crampet_primitives::CrampetError;

use crate::flow::Flow;
use crate::library::FlowLibrary;

/// Where a project's flows are kept: its `.crampet/flows/**/*.flow.yaml` files, the source of
/// truth for flow content (docs/02-architecture.md §5). `crampet-persistence` implements it.
pub trait FlowRepository: Send + Sync {
    /// Every flow, read and checked as a set: `FLOW_INVALID` naming every problem (see
    /// `FlowLibrary::from_files`).
    fn library(&self) -> impl Future<Output = Result<FlowLibrary, CrampetError>> + Send;

    /// Writes `flow` in canonical form, to the file of the flow with its id or, for a new flow,
    /// to the path its id implies. `FLOW_INVALID` when the flows wouldn't hold as a set with it
    /// (`FlowLibrary::saving`) or the others don't read.
    fn save(&self, flow: &Flow) -> impl Future<Output = Result<(), CrampetError>> + Send;
}
