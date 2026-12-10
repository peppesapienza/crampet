//! `SessionReplayTests.swift`: the replay service on the log of a run whose simulator didn't
//! boot, four entries minutes apart in the log.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crampet_engine::{SessionEntry, SessionEvent, SessionState};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, SessionId};
use crampet_workspace::sessions::{Pacing, SessionEvents, SessionReplay};

async fn entries(
    replay: &SessionReplay,
    session: &SessionId,
    seq: u64,
) -> Result<Vec<SessionEntry>, CrampetError> {
    replay.events(session, seq).await.collect().await
}

fn boot(session: SessionId, pacing: Pacing) -> SessionReplay {
    SessionReplay::fixture("boot-timeout", session, pacing)
}

#[tokio::test]
async fn streams_every_entry_in_order() {
    let session = SessionId::new();
    let entries = entries(&boot(session, Pacing::Immediate), &session, 1)
        .await
        .unwrap();
    let seqs: Vec<u64> = entries.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, [1, 2, 3, 4]);
    assert_eq!(
        entries[0].event,
        SessionEvent::StateChanged {
            state: SessionState::Queued,
            error: None
        }
    );
}

#[tokio::test]
async fn starts_at_the_number_asked() {
    let session = SessionId::new();
    let replay = boot(session, Pacing::Immediate);
    let from_three: Vec<u64> = entries(&replay, &session, 3)
        .await
        .unwrap()
        .iter()
        .map(|e| e.seq)
        .collect();
    assert_eq!(from_three, [3, 4]);
    assert_eq!(entries(&replay, &session, 5).await.unwrap().len(), 0);
}

#[tokio::test]
async fn recorded_pacing_yields_the_same_entries_with_gaps_capped() {
    let session = SessionId::new();
    let paced = boot(
        session,
        Pacing::Recorded {
            max_gap: Duration::from_millis(1),
        },
    );
    let start = Instant::now();
    let entries = entries(&paced, &session, 1).await.unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "The 4-minute gap in the log wasn't capped"
    );
    let immediate = self::entries(&boot(session, Pacing::Immediate), &session, 1)
        .await
        .unwrap();
    assert_eq!(entries, immediate);
}

#[tokio::test]
async fn stops_pacing_when_the_reader_stops() {
    let session = SessionId::new();
    let paced = boot(
        session,
        Pacing::Recorded {
            max_gap: Duration::from_secs(30),
        },
    );
    let mut stream = paced.events(&session, 1).await;
    let mut read = 0;
    // A reader that stops ends the stream rather than waiting out the gap.
    let _ = tokio::time::timeout(Duration::from_millis(200), async {
        while let Some(entry) = stream.next().await {
            entry.unwrap();
            read += 1;
        }
    })
    .await;
    drop(stream);
    assert!(read < 4, "read {read} entries");
}

#[tokio::test]
async fn a_session_it_has_no_folder_for_fails_the_stream_like_the_engine_does() {
    let replay = SessionReplay::fixture("boot-timeout", SessionId::new(), Pacing::Immediate);
    let error = entries(&replay, &SessionId::new(), 1).await.unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
}

#[tokio::test]
async fn serves_each_session_from_its_own_folder() {
    let (session, other) = (SessionId::new(), SessionId::new());
    let replay = SessionReplay::new(
        HashMap::from([
            (session, SessionReplay::fixture_folder("boot-timeout")),
            (other, SessionReplay::fixture_folder("cancelled-run")),
        ]),
        Pacing::Immediate,
    );
    assert_eq!(entries(&replay, &session, 1).await.unwrap().len(), 4);
    assert!(entries(&replay, &other, 1).await.unwrap().len() > 4);
}

#[tokio::test]
async fn a_missing_log_fails_the_stream_like_the_engine_does() {
    let session = SessionId::new();
    let replay = SessionReplay::folder(
        PathBuf::from("/nonexistent/session"),
        session,
        Pacing::Immediate,
    );
    let error = entries(&replay, &session, 1).await.unwrap_err();
    assert_eq!(error.code, Code::StorageFailed);
}
