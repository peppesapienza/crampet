//! `Engine+StartedSessions.swift`.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use crampet_persistence::SessionFolder;
use crampet_primitives::SessionId;

use crate::live_session::LiveSession;

/// The sessions an engine started: a running one for `events` and `cancel`, an ended one by its
/// folder only, so the session and the secret values its log redacted are let go (#121) while
/// `events` can still replay it when the index doesn't know it.
#[derive(Default)]
pub(crate) struct StartedSessions {
    entries: HashMap<SessionId, Entry>,
    /// The ended ones, oldest first.
    ended: VecDeque<SessionId>,
}

#[derive(Clone)]
pub(crate) enum Entry {
    Running(Arc<LiveSession>),
    Ended(SessionFolder),
}

impl StartedSessions {
    /// Older ended sessions are still found through the index, unless it never had them (a
    /// failed build).
    pub(crate) const ENDED_LIMIT: usize = 256;

    pub(crate) fn get(&self, id: &SessionId) -> Option<Entry> {
        self.entries.get(id).cloned()
    }

    pub(crate) fn running(&self, id: &SessionId) -> Option<Arc<LiveSession>> {
        match self.entries.get(id) {
            Some(Entry::Running(session)) => Some(Arc::clone(session)),
            _ => None,
        }
    }

    pub(crate) fn start(&mut self, session: Arc<LiveSession>) {
        self.entries.insert(session.id, Entry::Running(session));
    }

    pub(crate) fn end(&mut self, session: &LiveSession) {
        self.entries
            .insert(session.id, Entry::Ended(session.folder.clone()));
        self.ended.push_back(session.id);
        if self.ended.len() > Self::ENDED_LIMIT
            && let Some(oldest) = self.ended.pop_front()
        {
            self.entries.remove(&oldest);
        }
    }
}
