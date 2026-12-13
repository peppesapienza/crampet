use std::collections::HashMap;
#[cfg(debug_assertions)]
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use crampet_engine::Engine;
use crampet_engine::session_event::{SessionEntry, SessionEvent};

use crampet_primitives::{CrampetError, SessionId};

use super::{SessionEntries, SessionEvents, unknown_session};

/// Serves a recorded session folder's `events.ndjson` as `Engine::events` would (D61), for
/// previews and tests. The entries are decoded with Engine's own `SessionEvent`, so a change to it
/// fails the tests until the log is recorded again (D46).
///
/// Each session is a folder under its id, as in Engine's store; an id it has no folder for fails
/// the stream with `INVALID_ARGS`, as Engine's does. A recorded log with no terminal entry that no
/// process is writing is one whose process died, and ends with the `abandoned` entry Engine's
/// stream gives such a session (ADR-0016), numbered after the log's and at its last entry's time.
#[derive(Debug, Clone)]
pub struct SessionReplay {
    /// The session folders by id, each with an `events.ndjson` in it.
    folders: HashMap<SessionId, PathBuf>,
    pacing: Pacing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Pacing {
    /// Every entry at once.
    #[default]
    Immediate,
    /// Each entry after the time that passed between it and the previous one when recorded, at
    /// most `max_gap`: times are to the second, and a build takes minutes.
    Recorded { max_gap: Duration },
}

impl SessionReplay {
    pub fn new(folders: HashMap<SessionId, PathBuf>, pacing: Pacing) -> Self {
        Self { folders, pacing }
    }

    /// A replay of the one `folder`, as session `session`.
    pub fn folder(folder: impl Into<PathBuf>, session: SessionId, pacing: Pacing) -> Self {
        Self::new(HashMap::from([(session, folder.into())]), pacing)
    }

    /// The log at `fixtures/recordings/sessions/<name>/`, found from this checkout's sources: for
    /// previews and tests, so release builds carry no build machine's path.
    #[cfg(debug_assertions)]
    pub fn fixture_folder(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/recordings/sessions")
            .join(name)
    }

    /// The fixture `name` as session `session`.
    #[cfg(debug_assertions)]
    pub fn fixture(name: &str, session: SessionId, pacing: Pacing) -> Self {
        Self::folder(Self::fixture_folder(name), session, pacing)
    }

    /// The log's entries from number `seq`, with the `abandoned` end of a log nothing writes.
    fn entries(&self, session: &SessionId, seq: u64) -> Result<Vec<SessionEntry>, CrampetError> {
        let folder = self
            .folders
            .get(session)
            .ok_or_else(|| unknown_session(session))?;
        let logged = Engine::recorded_events(folder, 1)?;
        let mut recorded: Vec<SessionEntry> =
            logged.iter().filter(|e| e.seq >= seq).cloned().collect();
        if let Some(end) = logged.last()
            && !end.event.is_end()
            && end.seq + 1 >= seq
            && !Engine::is_writing(folder)
        {
            recorded.push(SessionEvent::abandoned(end.seq + 1, end.at));
        }
        Ok(recorded)
    }
}

#[async_trait]
impl SessionEvents for SessionReplay {
    /// Fails with `INVALID_ARGS` for a session it has no folder for and `STORAGE_FAILED` when the
    /// log can't be read, as the engine's does.
    async fn events(&self, session: &SessionId, seq: u64) -> SessionEntries {
        let entries = match self.entries(session, seq) {
            Ok(entries) => entries,
            Err(error) => return SessionEntries::failed(error),
        };
        let Pacing::Recorded { max_gap } = self.pacing else {
            return SessionEntries::of(entries);
        };
        let (sender, stream) = SessionEntries::channel();
        // Pacing outlives this call: the caller reads the stream, and dropping it ends the task
        // at its next entry.
        tokio::spawn(async move {
            let mut previous = entries.first().map(|entry| entry.at);
            for entry in entries {
                if let Some(gap) = previous.and_then(|p| entry.at.duration_since(p).ok())
                    && !gap.is_zero()
                {
                    tokio::time::sleep(gap.min(max_gap)).await;
                }
                previous = Some(entry.at);
                if sender.send(Ok(entry)).is_err() {
                    return;
                }
            }
        });
        stream
    }
}
