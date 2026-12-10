//! `Workspace/Sessions`: a session's events and the project's sessions, as the app follows and
//! lists them.

mod list;
mod recorded;
mod replay;

use async_trait::async_trait;
use crampet_engine::{SessionEntry, SessionSummary};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId};
use crampet_projects::Project;
use tokio::sync::mpsc;

pub use list::SessionListModel;
pub use recorded::RecordedSessionModel;
pub use replay::{Pacing, SessionReplay};

/// What the app needs from `Engine::events`: a session's event log, then its live events.
/// `crampet-app` forwards Engine's `EventStream` into one; previews and tests use
/// [`SessionReplay`].
#[async_trait]
pub trait SessionEvents: Send + Sync + std::fmt::Debug {
    /// The entries of `session` from number `seq` (counting from 1), until the one that ends it.
    async fn events(&self, session: &SessionId, seq: u64) -> SessionEntries;
}

/// What the app needs from `Engine::sessions`.
#[async_trait]
pub trait SessionListing: Send + Sync + std::fmt::Debug {
    /// The project's sessions, newest first.
    async fn sessions(
        &self,
        project: &Project,
        limit: usize,
    ) -> Result<Vec<SessionSummary>, CrampetError>;
}

/// A session's entries as they come. It ends after the session's terminal entry, or with the
/// error that kept it from reading one; dropping it stops following.
#[derive(Debug)]
pub struct SessionEntries {
    receiver: mpsc::UnboundedReceiver<Result<SessionEntry, CrampetError>>,
}

/// Where a [`SessionEntries`] gets its entries: an entry sent after the reader dropped the stream
/// is refused, which is how a producer knows to stop.
pub type EntrySender = mpsc::UnboundedSender<Result<SessionEntry, CrampetError>>;

impl SessionEntries {
    pub fn channel() -> (EntrySender, Self) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (sender, Self { receiver })
    }

    /// One that gives `entries`, then ends.
    pub fn of(entries: impl IntoIterator<Item = SessionEntry>) -> Self {
        let (sender, stream) = Self::channel();
        for entry in entries {
            let _ = sender.send(Ok(entry));
        }
        stream
    }

    /// One that ends with `error` at once.
    pub fn failed(error: CrampetError) -> Self {
        let (sender, stream) = Self::channel();
        let _ = sender.send(Err(error));
        stream
    }

    /// The next entry; `None` once the stream has ended.
    pub async fn next(&mut self) -> Option<Result<SessionEntry, CrampetError>> {
        self.receiver.recv().await
    }

    /// Every entry to the end, or the error that ended it early.
    pub async fn collect(mut self) -> Result<Vec<SessionEntry>, CrampetError> {
        let mut entries = Vec::new();
        while let Some(entry) = self.next().await {
            entries.push(entry?);
        }
        Ok(entries)
    }

    /// What has arrived and not been read, without waiting.
    fn ready(&mut self) -> Option<Result<SessionEntry, CrampetError>> {
        self.receiver.try_recv().ok()
    }
}

/// `SessionEvents+Following.swift`: reads `session`'s entries from number `seq` until it ends or
/// the stream fails, handing `apply` everything that has arrived at once as one batch. A past
/// session's log arrives at once: applied an entry at a time, a view would draw every step
/// appearing. The entries before a failure are applied before it's returned.
pub(crate) async fn follow(
    events: &dyn SessionEvents,
    session: &SessionId,
    seq: u64,
    mut apply: impl FnMut(Vec<SessionEntry>),
) -> Result<(), CrampetError> {
    let mut entries = events.events(session, seq).await;
    while let Some(first) = entries.next().await {
        let mut batch = vec![first?];
        while let Some(entry) = entries.ready() {
            match entry {
                Ok(entry) => batch.push(entry),
                Err(error) => {
                    apply(batch);
                    return Err(error);
                }
            }
        }
        apply(batch);
    }
    Ok(())
}

/// As Engine's `events` fails for a session it doesn't know.
pub(crate) fn unknown_session(session: &SessionId) -> CrampetError {
    CrampetError::new(
        Code::InvalidArguments,
        format!("There's no session {session}"),
    )
    .with_hint("List a project's sessions with `sessions(of:)`.")
}
