use crate::support;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crampet_persistence::event_log::Entry;
use crampet_persistence::{EventLog, LoggedEvent};
use crampet_primitives::SecretRedaction;
use crampet_primitives::error::Code;
use serde::{Deserialize, Serialize};
use support::{TemporaryFolder, expect_code, since_reference};

/// A session's events, encoded as Swift encodes such an enum.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum TestEvent {
    Started {
        flow: String,
    },
    Note {
        #[serde(rename = "_0")]
        text: String,
    },
    Finished {
        passed: bool,
    },
}

impl LoggedEvent for TestEvent {
    fn redacting_secrets(&self, redaction: &SecretRedaction) -> Self {
        match self {
            TestEvent::Note { text } => note(&redaction.redacting(text)),
            other => other.clone(),
        }
    }
}

type Log = EventLog<TestEvent>;

fn note(text: &str) -> TestEvent {
    TestEvent::Note {
        text: text.to_owned(),
    }
}

fn events() -> Vec<TestEvent> {
    vec![
        TestEvent::Started {
            flow: "auth.sign-in-open-settings".to_owned(),
        },
        note("s1 passed"),
        note("s2 passed"),
        note("line\nbreaks and \"quotes\" stay on one line"),
        TestEvent::Finished { passed: true },
    ]
}

fn start() -> SystemTime {
    since_reference(813_661_920.123_456_7)
}

fn open(path: &Path) -> Log {
    Log::open(path, SecretRedaction::none()).unwrap()
}

fn entries(path: &Path, from: u64) -> Vec<Entry<TestEvent>> {
    Log::entries(path, from).unwrap()
}

#[test]
fn a_log_reads_back_what_was_appended_from_any_number() {
    // Given five events, one with a line break
    let folder = TemporaryFolder::new();
    let path = folder.join("session/events.ndjson");

    // When appended
    let log = open(&path);
    let mut written = Vec::new();
    for (index, event) in events().iter().enumerate() {
        let at = start() + Duration::from_secs(index as u64);
        written.push(log.append(event, at).unwrap());
    }
    log.close().unwrap();

    // Then they're numbered from 1
    assert_eq!(
        written.iter().map(|entry| entry.seq).collect::<Vec<_>>(),
        [1, 2, 3, 4, 5]
    );
    assert_eq!(
        written
            .iter()
            .map(|entry| entry.event.clone())
            .collect::<Vec<_>>(),
        events()
    );

    // And read back from any number, times to the second
    assert_eq!(entries(&path, 1), written);
    assert_eq!(entries(&path, 0), written);
    assert_eq!(entries(&path, 4), written[3..]);
    assert_eq!(entries(&path, 6), []);
}

#[test]
fn a_torn_last_line_is_skipped_then_cut_off() {
    // Given a log a crash left mid-append
    let folder = TemporaryFolder::new();
    let path = folder.join("events.ndjson");
    let log = open(&path);
    for event in &events()[..3] {
        log.append(event, start()).unwrap();
    }
    log.close().unwrap();
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(br#"{"seq":4,"at":"2026-10-14T09:12:01Z","event":{"no"#)
        .unwrap();
    drop(file);

    // When read
    let before = entries(&path, 1);

    // Then the torn line is skipped
    assert_eq!(
        before
            .iter()
            .map(|entry| entry.event.clone())
            .collect::<Vec<_>>(),
        events()[..3]
    );

    // When opened again and appended to
    let reopened = open(&path);
    let next = reopened
        .append(&TestEvent::Finished { passed: false }, start())
        .unwrap();
    reopened.close().unwrap();

    // Then numbering follows the last whole line
    assert_eq!(next.seq, 4);
    let mut expected = before;
    expected.push(next.clone());
    assert_eq!(entries(&path, 1), expected);
    assert_eq!(entries(&path, 4), [next]);
}

#[test]
fn a_log_with_only_a_torn_line_starts_at_one() {
    // Given nothing but half a line
    let folder = TemporaryFolder::new();
    let path = folder.join("events.ndjson");
    fs::write(&path, br#"{"seq":1,"at""#).unwrap();

    // When / Then it reads as empty
    assert_eq!(entries(&path, 1), []);

    // And the first event is number 1
    let log = open(&path);
    assert_eq!(log.append(&note("first"), start()).unwrap().seq, 1);
    assert_eq!(
        entries(&path, 1)
            .into_iter()
            .map(|entry| entry.event)
            .collect::<Vec<_>>(),
        [note("first")]
    );
}

#[test]
fn every_event_is_redacted_before_its_written() {
    // Given a log that knows a secret
    let folder = TemporaryFolder::new();
    let path = folder.join("events.ndjson");
    let log = Log::open(
        &path,
        SecretRedaction::new([("TEST_USER_PASSWORD", "hunter2")]),
    )
    .unwrap();

    // When an event holds it
    let entry = log
        .append(
            &note("typed hunter2 into signIn.password"),
            SystemTime::now(),
        )
        .unwrap();

    // Then neither the entry, the file nor `Debug` has it
    assert_eq!(
        entry.event,
        note("typed ${secrets.TEST_USER_PASSWORD} into signIn.password")
    );
    assert_eq!(entries(&path, 1), [entry]);
    assert!(!fs::read_to_string(&path).unwrap().contains("hunter2"));
    assert!(!format!("{log:?} {log:#?}").contains("hunter2"));
}

#[test]
fn a_log_whose_lines_arent_its_entries_is_refused() {
    // Given a log of one entry
    let folder = TemporaryFolder::new();
    let path = folder.join("events.ndjson");
    let log = open(&path);
    log.append(
        &TestEvent::Started {
            flow: "a".to_owned(),
        },
        start(),
    )
    .unwrap();
    log.close().unwrap();
    let first = fs::read_to_string(&path).unwrap();

    // When / Then a line out of place is refused
    fs::write(&path, first.repeat(2)).unwrap();
    expect_code(Code::StorageFailed, Log::entries(&path, 1));
    expect_code(
        Code::StorageFailed,
        Log::open(&path, SecretRedaction::none()),
    );
    expect_code(Code::StorageFailed, Log::entries(&path, 2));

    // And so is a line that isn't an entry
    fs::write(&path, first + "not json\n").unwrap();
    expect_code(Code::StorageFailed, Log::entries(&path, 1));
    // Lines before the first one asked for aren't decoded.
    assert_eq!(entries(&path, 3), []);
}

#[test]
fn a_closed_log_takes_no_more_events() {
    // Given a log closed twice
    let folder = TemporaryFolder::new();
    let log = open(&folder.join("events.ndjson"));
    log.close().unwrap();
    log.close().unwrap();

    // When / Then appending fails
    expect_code(
        Code::StorageFailed,
        log.append(&note("late"), SystemTime::now()),
    );
}

#[test]
fn a_missing_log_cant_be_read() {
    // Given no file
    let path = std::env::temp_dir()
        .join(format!("nonexistent-{}", uuid::Uuid::new_v4()))
        .join("events.ndjson");

    // When / Then reading fails
    expect_code(Code::StorageFailed, Log::entries(&path, 1));
}
