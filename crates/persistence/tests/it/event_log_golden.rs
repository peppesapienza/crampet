//! `events.ndjson` against the Swift build's: every recorded session in
//! `fixtures/recordings/sessions` reads back, and appending its events again, at their times,
//! writes the same bytes (D42, D46). The events are kept as JSON values: their types
//! (`SessionEvent`) are Engine's and come with its port.

use crate::support;

use std::fs;
use std::path::PathBuf;

use crampet_persistence::{EventLog, LoggedEvent};
use crampet_primitives::SecretRedaction;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use support::TemporaryFolder;

/// An event as the log holds it, whatever its type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
struct Recorded(Value);

impl LoggedEvent for Recorded {
    fn redacting_secrets(&self, _: &SecretRedaction) -> Self {
        self.clone()
    }
}

fn sessions() -> Vec<PathBuf> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/recordings/sessions");
    let mut sessions: Vec<PathBuf> = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.join("events.ndjson").exists())
        .collect();
    sessions.sort();
    sessions
}

#[test]
fn every_recorded_session_reads_back_and_writes_the_same_lines() {
    // Given every recorded session
    let sessions = sessions();
    assert_eq!(
        sessions
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
        [
            "authored-flow",
            "boot-timeout",
            "cancelled-run",
            "failed-step",
            "fixture-flows",
            "frame-track",
            "heal-needs-human",
            "healed-step",
            "orphaned-run",
            "promoted-fallback"
        ]
    );

    // When each log is read and appended to a new one
    for session in sessions {
        let recorded = session.join("events.ndjson");
        let entries = EventLog::<Recorded>::entries(&recorded, 1).unwrap();
        // The log writes LF on every OS; a Windows checkout may have turned the fixture's into
        // CRLF.
        let original = String::from_utf8(fs::read(&recorded).unwrap())
            .unwrap()
            .replace("\r\n", "\n")
            .into_bytes();
        assert_eq!(
            entries.len(),
            original.split(|byte| *byte == b'\n').count() - 1,
            "{}",
            session.display()
        );
        let folder = TemporaryFolder::new();
        let copy = folder.join("events.ndjson");
        let log = EventLog::<Recorded>::open(&copy, SecretRedaction::none()).unwrap();
        for entry in &entries {
            let appended = log.append(&entry.event, entry.at).unwrap();
            assert_eq!(&appended, entry);
        }
        log.close().unwrap();

        // Then the bytes are the same
        let written = fs::read(&copy).unwrap();
        for (number, (line, expected)) in written
            .split(|byte| *byte == b'\n')
            .zip(original.split(|byte| *byte == b'\n'))
            .enumerate()
        {
            assert_eq!(
                String::from_utf8_lossy(line),
                String::from_utf8_lossy(expected),
                "line {} of {}",
                number + 1,
                session.display()
            );
        }
        assert_eq!(written, original, "{}", session.display());
    }
}
