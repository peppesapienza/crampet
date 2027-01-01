//! The replay service on the log of a run whose simulator didn't
//! boot, four entries minutes apart in the log.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};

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
async fn streams_the_entries_in_order_from_the_number_asked() {
    let session = SessionId::new();
    // Given a log of four entries
    let replay = boot(session, Pacing::Immediate);
    for (from, expected) in [(1, &[1, 2, 3, 4][..]), (3, &[3, 4]), (5, &[])] {
        // When it's read from a number
        let entries = entries(&replay, &session, from).await.unwrap();

        // Then the entries from there come in order
        let seqs: Vec<u64> = entries.iter().map(|e| e.seq).collect();
        assert_eq!(seqs, expected, "from {from}");
        if from == 1 {
            let queued = SessionEvent::StateChanged {
                state: SessionState::Queued,
                error: None,
            };
            assert_eq!(entries[0].event, queued);
        }
    }
}

#[tokio::test]
async fn recorded_pacing_yields_the_same_entries_with_gaps_capped() {
    // Given a log with a four-minute gap, capped to a millisecond
    let session = SessionId::new();
    let paced = boot(
        session,
        Pacing::Recorded {
            max_gap: Duration::from_millis(1),
        },
    );

    // When it's replayed at its recorded pace
    let start = Instant::now();
    let entries = entries(&paced, &session, 1).await.unwrap();

    // Then it's quick and gives the same entries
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
    // Given a replay that waits out long gaps
    let session = SessionId::new();
    let paced = boot(
        session,
        Pacing::Recorded {
            max_gap: Duration::from_secs(30),
        },
    );

    // When the reader gives up
    let mut stream = paced.events(&session, 1).await;
    let mut read = 0;
    let _ = tokio::time::timeout(Duration::from_millis(50), async {
        while let Some(entry) = stream.next().await {
            entry.unwrap();
            read += 1;
        }
    })
    .await;

    // Then the stream ends early rather than wait
    drop(stream);
    assert!(read < 4, "read {read} entries");
}

#[tokio::test]
async fn a_session_it_cant_read_fails_the_stream_like_the_engine_does() {
    let session = SessionId::new();
    // Given a session the replay has no folder for, and one whose log is missing
    let unknown = SessionReplay::fixture("boot-timeout", SessionId::new(), Pacing::Immediate);
    let missing = SessionReplay::folder(
        PathBuf::from("/nonexistent/session"),
        session,
        Pacing::Immediate,
    );
    for (name, replay, code) in [
        ("unknown session", unknown, Code::InvalidArguments),
        ("missing log", missing, Code::StorageFailed),
    ] {
        // When it's read
        let error = entries(&replay, &session, 1).await.unwrap_err();

        // Then the stream fails with the engine's code
        assert_eq!(error.code, code, "{name}");
    }
}

#[tokio::test]
async fn serves_each_session_from_its_own_folder() {
    // Given two sessions recorded apart
    let (session, other) = (SessionId::new(), SessionId::new());
    let replay = SessionReplay::new(
        HashMap::from([
            (session, SessionReplay::fixture_folder("boot-timeout")),
            (other, SessionReplay::fixture_folder("cancelled-run")),
        ]),
        Pacing::Immediate,
    );

    // When / Then each reads its own log
    assert_eq!(entries(&replay, &session, 1).await.unwrap().len(), 4);
    assert!(entries(&replay, &other, 1).await.unwrap().len() > 4);
}
