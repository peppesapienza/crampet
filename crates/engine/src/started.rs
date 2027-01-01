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

    pub(crate) fn all_running(&self) -> Vec<Arc<LiveSession>> {
        self.entries
            .values()
            .filter_map(|entry| match entry {
                Entry::Running(session) => Some(Arc::clone(session)),
                Entry::Ended(_) => None,
            })
            .collect()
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

/// What an engine holds of a session it started, for tests of #121: a running session only
/// weakly, so a test can see it let go.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub enum StartedSession {
    Running(std::sync::Weak<dyn std::any::Any + Send + Sync>),
    Ended(std::path::PathBuf),
}

impl crate::Engine {
    #[doc(hidden)]
    pub fn started_session(&self, session: &SessionId) -> Option<StartedSession> {
        match self.started().get(session)? {
            Entry::Running(running) => {
                let running: Arc<dyn std::any::Any + Send + Sync> = running;
                Some(StartedSession::Running(Arc::downgrade(&running)))
            }
            Entry::Ended(folder) => Some(StartedSession::Ended(folder.path().to_owned())),
        }
    }

    #[doc(hidden)]
    pub fn is_running_any(&self) -> bool {
        self.started()
            .entries
            .values()
            .any(|entry| matches!(entry, Entry::Running(_)))
    }
}

#[cfg(test)]
mod tests {
    use crampet_persistence::SessionFolder;
    use crampet_primitives::{SecretRedaction, SessionId};

    use super::StartedSessions;
    use crate::live_session::LiveSession;

    #[test]
    fn the_engine_keeps_only_the_last_ended_sessions_folders() {
        // Given one session on disk, ended under a new id each time: a lock and a log apiece
        // would make this the crate's slowest unit test
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&root).unwrap();
        let folder = SessionFolder::new(&root);
        let mut session =
            LiveSession::new(SessionId::new(), folder, SecretRedaction::default()).unwrap();
        let mut started = StartedSessions::default();
        let ids: Vec<SessionId> = (0..=StartedSessions::ENDED_LIMIT)
            .map(|_| SessionId::new())
            .collect();

        // When one more than the limit ends
        for id in &ids {
            session.id = *id;
            started.end(&session);
        }

        // Then the oldest is forgotten
        assert_eq!(started.ended.len(), StartedSessions::ENDED_LIMIT);
        assert!(started.get(&ids[0]).is_none());
        assert!(started.get(&ids[1]).is_some());
        drop(session);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
