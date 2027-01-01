use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use crampet_engine::RunOutcome;
use crampet_engine::session_event::SessionState;

use crampet_primitives::SessionId;
use crampet_primitives::error::Code;
use crampet_workspace::runs::{RunModel, RunViewState};
use crampet_workspace::sessions::{Pacing, SessionEntries, SessionEvents, SessionReplay};

/// Wraps another service and notes what was asked of it.
#[derive(Debug)]
struct RecordingEvents {
    base: SessionReplay,
    requests: Mutex<Vec<(SessionId, u64)>>,
}

#[async_trait]
impl SessionEvents for RecordingEvents {
    async fn events(&self, session: &SessionId, seq: u64) -> SessionEntries {
        self.requests.lock().unwrap().push((*session, seq));
        self.base.events(session, seq).await
    }
}

#[tokio::test]
async fn follows_a_session_to_its_end() {
    // Given a session that timed out booting
    let session = SessionId::new();
    let mut model = RunModel::new(Arc::new(SessionReplay::fixture(
        "boot-timeout",
        session,
        Pacing::Immediate,
    )));
    assert_eq!(model.state.phase(), SessionState::Queued);

    // When it's followed
    model.follow(&session).await;

    // Then the state ends in that error
    assert_eq!(model.state.phase(), SessionState::Error);
    assert_eq!(model.state.outcome(), Some(RunOutcome::Error));
    assert_eq!(
        model.state.error.as_ref().map(|e| e.code),
        Some(Code::Timeout)
    );
    assert_eq!(model.state.last_seq, 4);
    assert!(model.failure.is_none());
}

#[tokio::test]
async fn following_again_resumes_after_the_last_entry() {
    // Given two sessions, noting what is asked of each
    let (session, other) = (SessionId::new(), SessionId::new());
    let folder = SessionReplay::fixture_folder("boot-timeout");
    let sessions = Arc::new(RecordingEvents {
        base: SessionReplay::new(
            HashMap::from([(session, folder.clone()), (other, folder)]),
            Pacing::Immediate,
        ),
        requests: Mutex::default(),
    });
    let mut model = RunModel::new(sessions.clone());

    // When one is followed twice, then the other
    model.follow(&session).await;
    model.follow(&session).await;
    model.follow(&other).await;

    // Then the second read resumes and the other starts over
    let from: Vec<u64> = sessions
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|(_, seq)| *seq)
        .collect();
    assert_eq!(from, [1, 5, 1]);
    assert_eq!(model.state.last_seq, 4);
}

#[tokio::test]
async fn keeps_why_following_failed() {
    let session = SessionId::new();
    let missing = SessionReplay::folder(
        PathBuf::from("/nonexistent/session"),
        session,
        Pacing::Immediate,
    );
    let known = SessionReplay::fixture("boot-timeout", session, Pacing::Immediate);
    // Given a log that's missing, and a session that isn't known
    for (name, replay, followed, code) in [
        ("missing log", missing, session, Code::StorageFailed),
        (
            "unknown session",
            known,
            SessionId::new(),
            Code::InvalidArguments,
        ),
    ] {
        let mut model = RunModel::new(Arc::new(replay));

        // When it's followed
        model.follow(&followed).await;

        // Then the failure is kept and the state stays empty
        assert_eq!(model.failure.as_ref().map(|e| e.code), Some(code), "{name}");
        assert_eq!(model.state, RunViewState::default(), "{name}");
    }
}
