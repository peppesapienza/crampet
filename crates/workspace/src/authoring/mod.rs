//! `Workspace/Authoring`: the Author screen's session, folded from its events.

mod feed;
mod model;
mod review;
mod view_state;

use async_trait::async_trait;
use crampet_engine::{AuthoringReply, AuthoringRequest};

use crampet_primitives::{CrampetError, SessionId};
use crampet_projects::Project;

pub use feed::{Block, FeedItem, FeedKind, FeedStep, Note, Turn, operator_turns};
pub use model::AuthoringModel;
#[cfg(debug_assertions)]
pub use model::PreviewAuthoring;
pub use review::{Change, ChangeKind, SynthesisReview};
pub use view_state::{
    Agent, AuthoringViewState, Entry, Item, PlanProgress, Question, Recording, Saved, Verification,
};

/// What the Author screen needs from Engine's authoring sessions: `Engine::start_authoring` (its
/// handle's `session`), `Engine::reply` and `Engine::cancel`.
#[async_trait]
pub trait AuthoringSessions: Send + Sync + std::fmt::Debug {
    /// Starts authoring and returns its session once its start is logged: its progress, and
    /// what it waits for, are the session's events.
    async fn start_authoring_session(
        &self,
        project: &Project,
        request: AuthoringRequest,
    ) -> Result<SessionId, CrampetError>;

    /// The human's answer to what the session waits for; it fails for one its state doesn't
    /// take.
    async fn reply(&self, session: &SessionId, reply: AuthoringReply) -> Result<(), CrampetError>;

    /// Returns once the session has ended `cancelled`.
    async fn cancel(&self, session: &SessionId);
}
