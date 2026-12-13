//! `Workspace/Evidence`: a session's evidence as its Evidence tab shows it.

mod item;
mod model;
mod preview;
mod snapshot_preview;

use async_trait::async_trait;
use crampet_device::Snapshot;
use crampet_engine::{LastGreenEvidence, SessionEvidence};

use crampet_execution::StepPath;
use crampet_primitives::{CrampetError, FlowId, SessionId};
use std::path::Path;

pub use item::{EvidenceGroup, EvidenceItem, EvidenceItemKind};
pub use model::{Candidate, Comparison, EvidenceModel, EvidencePhase, Preview, Stop};
pub use preview::{PreviewEvidence, RecordedEvidence};
pub(crate) use snapshot_preview::nearest;
pub use snapshot_preview::{Mark, PreviewElement, SnapshotPreview};

/// What the Evidence tab needs from Engine: `Engine::evidence`, `Engine::snapshot` and #308's
/// `last_green_evidence`. Previews and tests use [`PreviewEvidence`].
#[async_trait]
pub trait EvidenceReading: Send + Sync + std::fmt::Debug {
    async fn evidence(&self, session: &SessionId) -> Result<SessionEvidence, CrampetError>;

    async fn snapshot(&self, file: &Path) -> Result<Snapshot, CrampetError>;

    /// The same step in the last run that passed `flow`, before `session`'s.
    async fn last_green_evidence(
        &self,
        flow: &FlowId,
        step: &StepPath,
        session: &SessionId,
    ) -> Result<Option<LastGreenEvidence>, CrampetError>;
}
