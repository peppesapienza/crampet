//! `Engine+Sessions.swift`, `SessionLiveness.swift` and `SessionSummary.swift`: past sessions.
//!
//! The index lists a project's, and a session's folder in the store holds its log. A run session
//! is indexed once its device is ready (`runStarted`), so one that failed before that isn't
//! listed. A run with `--artifacts-dir` is indexed but its log is outside the store, so it isn't
//! listed either: `recorded_events` reads that folder. A session whose process died is
//! `abandoned` here, without anything written (ADR-0016).

use std::collections::HashMap;
use std::fs;
use std::time::{Duration, SystemTime};

use crampet_execution::{Run, RunRepository, RunResultStatus, RunStatus};
use crampet_persistence::lock::State;
use crampet_persistence::{SessionFolder, SessionLock, SessionStore, SqliteRunRepository};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, RunId, SessionId};
use crampet_projects::Project;

use crate::Engine;
use crate::live_session::EventStream;
use crate::session_event::{SessionEntry, SessionEvent, SessionState};

/// A session as a list shows it: what the index knows, without reading its log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummary {
    pub id: SessionId,
    pub kind: SessionKind,
    /// `abandoned` when the index says it runs but its process is gone (ADR-0016).
    pub state: SessionState,
    pub started_at: SystemTime,
    /// `None` while it runs; for an `abandoned` session, when its log was last written to.
    pub ended_at: Option<SystemTime>,
    pub run: Option<RunId>,
    /// The verdicts of the flows that have finished, in the order they ran.
    pub flows: Vec<SummaryFlow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionKind {
    Run,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SummaryFlow {
    pub id: FlowId,
    pub status: RunResultStatus,
}

/// Whether the writer of a session whose log has no terminal entry is still there (ADR-0016).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Liveness {
    Live,
    /// Its writer is gone; `last_write` is when its log was last written to.
    Abandoned {
        last_write: SystemTime,
    },
}

impl Liveness {
    /// How long a session without a lock may go without a write before it is called lost. Only
    /// sessions older than the lock lack one; a new session never needs this.
    pub(crate) const QUIET_LIMIT: Duration = Duration::from_hours(1);

    /// `lock` is what probing the session's lock found, `last_write` when the log was last
    /// written to (`None` if it doesn't exist).
    pub(crate) fn new(lock: State, last_write: Option<SystemTime>, now: SystemTime) -> Self {
        match (lock, last_write) {
            (State::Free, last_write) => Liveness::Abandoned {
                last_write: last_write.unwrap_or(now),
            },
            (State::Unknown, Some(last_write))
                if now
                    .duration_since(last_write)
                    .is_ok_and(|quiet| quiet > Self::QUIET_LIMIT) =>
            {
                Liveness::Abandoned { last_write }
            }
            (State::Held | State::Unreadable | State::Unknown, _) => Liveness::Live,
        }
    }

    /// Probes the session's lock, and reads the log's modification time only when the lock
    /// leaves it open.
    pub(crate) fn of(folder: &SessionFolder, now: SystemTime) -> Self {
        let lock = SessionLock::probe(&folder.lock());
        let last_write = if matches!(lock, State::Held | State::Unreadable) {
            None
        } else {
            fs::metadata(folder.events())
                .and_then(|metadata| metadata.modified())
                .ok()
        };
        Self::new(lock, last_write, now)
    }
}

/// How often a followed past session's log is read again.
const POLL: Duration = Duration::from_millis(500);

impl Engine {
    /// The project's sessions whose logs are in the store, newest first: those of every checkout
    /// of it, running, ended or abandoned (its process died without recording an end). `limit`
    /// is how many runs to look at, the newest. `STORAGE_FAILED` when the index can't be read.
    pub async fn sessions(
        &self,
        project: &Project,
        limit: usize,
    ) -> Result<Vec<SessionSummary>, CrampetError> {
        let repository = SqliteRunRepository::new(self.index()?);
        let store = SessionStore::new(&self.configuration().store);
        let mut runs: Vec<Run> = repository
            .runs(project.id(), limit)
            .await?
            .into_iter()
            .filter(|run| {
                store
                    .folder(&run.session_id, &run.project_id)
                    .events()
                    .exists()
            })
            .collect();
        let mut lost: HashMap<SessionId, SystemTime> = HashMap::new();
        for run in runs.iter().filter(|run| run.status == RunStatus::Running) {
            let folder = store.folder(&run.session_id, &run.project_id);
            if let Liveness::Abandoned { last_write } = Liveness::of(&folder, SystemTime::now()) {
                lost.insert(run.session_id, last_write);
            }
        }
        // A session lets go of its lock after it records its end, so one that ended since the
        // index was read isn't lost.
        for id in lost.keys().copied().collect::<Vec<_>>() {
            let Some(now) = repository.run_in_session(&id).await? else {
                continue;
            };
            if now.status == RunStatus::Running {
                continue;
            }
            lost.remove(&id);
            for run in &mut runs {
                if run.session_id == id {
                    *run = now.clone();
                }
            }
        }
        let ids: Vec<RunId> = runs.iter().map(|run| run.id).collect();
        let statuses = repository.statuses(&ids).await?;
        Ok(runs
            .into_iter()
            .map(|run| {
                let flows = statuses.get(&run.id).map_or_default(|flows| {
                    flows
                        .iter()
                        .map(|(id, status)| SummaryFlow {
                            id: id.clone(),
                            status: *status,
                        })
                        .collect()
                });
                let lost_at = lost.get(&run.session_id).copied();
                SessionSummary {
                    id: run.session_id,
                    kind: SessionKind::Run,
                    state: if lost_at.is_some() {
                        SessionState::Abandoned
                    } else {
                        session_state(run.status)
                    },
                    started_at: run.started_at,
                    ended_at: run.finished_at.or(lost_at),
                    run: Some(run.id),
                    flows,
                }
            })
            .collect())
    }

    /// An ended or past session's entries from number `seq`, read from its folder. The stream
    /// follows the log while its session is still running, as when `crampet run` started it,
    /// and ends after the terminal entry, or fails with `INVALID_ARGS` for a session it can't
    /// find. A session whose process died ends it with a `stateChanged(abandoned)` entry numbered
    /// after the log's last, which is not in the log.
    pub(crate) async fn past_events(&self, session: &SessionId, seq: u64) -> EventStream {
        let folder = match self.folder_of(session).await {
            Ok(folder) => folder,
            Err(error) => return EventStream::failed(error),
        };
        let (sender, stream) = EventStream::new();
        // The caller reads the stream after this returns; dropping it stops the polling.
        tokio::spawn(async move {
            let mut next = seq;
            let mut tail_known = false;
            loop {
                match read(&folder, next, tail_known) {
                    Ok((entries, is_over)) => {
                        if let Some(last) = entries.last() {
                            next = last.seq + 1;
                        }
                        for entry in entries {
                            if sender.send(Ok(entry)).is_err() {
                                return;
                            }
                        }
                        if is_over {
                            return;
                        }
                    }
                    Err(error) => {
                        let _ = sender.send(Err(error));
                        return;
                    }
                }
                tail_known = true;
                tokio::select! {
                    () = tokio::time::sleep(POLL) => {}
                    () = sender.closed() => return,
                }
            }
        });
        stream
    }
}

/// The entries of `folder`'s log from `seq`, and whether the log is over.
fn read(
    folder: &SessionFolder,
    seq: u64,
    tail_known: bool,
) -> Result<(Vec<SessionEntry>, bool), CrampetError> {
    // Before the log: a writer records its end before it lets go, so if it is gone by now, the
    // read below has all of the log there will be.
    let liveness = Liveness::of(folder, SystemTime::now());
    let entries = Engine::recorded_events(folder.path(), seq)?;
    // Without entries past `seq`, the log's last one is the only thing that says it's over.
    let last = if let Some(last) = entries.last() {
        Some(last.clone())
    } else if tail_known {
        None
    } else {
        Engine::recorded_events(folder.path(), 1)?.pop()
    };
    if last.as_ref().is_some_and(|last| last.event.is_end()) {
        return Ok((entries, true));
    }
    match liveness {
        Liveness::Abandoned { last_write } if entries.is_empty() => {
            let seq = last.map_or(seq.saturating_sub(1), |last| last.seq) + 1;
            Ok((vec![SessionEvent::abandoned(seq, last_write)], true))
        }
        _ => Ok((entries, false)),
    }
}

/// The index only says a run is running; its log has the precise state, and the run is only
/// recorded once its flows are about to execute.
fn session_state(status: RunStatus) -> SessionState {
    match status {
        RunStatus::Running => SessionState::Executing,
        RunStatus::Completed => SessionState::Completed,
        RunStatus::Error => SessionState::Error,
        RunStatus::Cancelled => SessionState::Cancelled,
    }
}

/// Following a session that neither the index nor the caller's folders know.
pub(crate) fn unknown_session(session: &SessionId) -> CrampetError {
    CrampetError::new(
        Code::InvalidArguments,
        format!("There's no session {session}"),
    )
    .with_hint("List a project's sessions with `sessions(of:)`.")
}

/// `SessionLivenessTests.swift` (ADR-0016): a session whose log has no end is lost when its lock
/// is free, or, for one without a lock, when its log has been quiet for an hour.
#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use crampet_persistence::lock::State;

    use super::Liveness;

    const DAY: Duration = Duration::from_hours(24);

    fn written() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_mins(29_857_582)
    }

    #[test]
    fn a_held_lock_is_alive_however_quiet_the_log() {
        let now = written() + DAY * 30;
        assert_eq!(
            Liveness::new(State::Held, Some(written()), now),
            Liveness::Live
        );
    }

    #[test]
    fn a_lock_it_cant_read_is_alive_however_quiet_the_log() {
        let now = written() + DAY * 30;
        assert_eq!(
            Liveness::new(State::Unreadable, Some(written()), now),
            Liveness::Live
        );
    }

    #[test]
    fn a_free_lock_is_lost_at_once() {
        let now = written() + Duration::from_secs(2);
        assert_eq!(
            Liveness::new(State::Free, Some(written()), now),
            Liveness::Abandoned {
                last_write: written()
            }
        );
    }

    #[test]
    fn a_free_lock_without_a_log_is_lost_as_of_now() {
        assert_eq!(
            Liveness::new(State::Free, None, written()),
            Liveness::Abandoned {
                last_write: written()
            }
        );
    }

    #[test]
    fn without_a_lock_an_hour_of_quiet_is_lost() {
        let limit = Liveness::QUIET_LIMIT;
        assert_eq!(
            Liveness::new(State::Unknown, Some(written()), written() + limit),
            Liveness::Live
        );
        assert_eq!(
            Liveness::new(
                State::Unknown,
                Some(written()),
                written() + limit + Duration::from_secs(1)
            ),
            Liveness::Abandoned {
                last_write: written()
            }
        );
    }

    #[test]
    fn without_a_lock_or_a_log_nothing_says_it_is_lost() {
        assert_eq!(
            Liveness::new(State::Unknown, None, written()),
            Liveness::Live
        );
    }

    #[test]
    fn a_log_written_in_the_future_is_alive() {
        // A clock set back: the age is negative.
        assert_eq!(
            Liveness::new(
                State::Unknown,
                Some(written() + Duration::from_hours(2)),
                written()
            ),
            Liveness::Live
        );
    }
}
