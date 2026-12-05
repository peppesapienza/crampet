//! `ProcessesTests/RedactingLogTests.swift`, case by case.

use std::collections::BTreeMap;

use spike_processes::{RedactingLog, SecretRedaction};

fn redaction() -> SecretRedaction {
    SecretRedaction::new(&BTreeMap::from([(
        "PASSWORD".to_owned(),
        "hunter2".to_owned(),
    )]))
}

#[test]
fn a_value_split_across_chunks_is_redacted() {
    let mut log = RedactingLog::new(redaction());
    let mut written = log.write(b"t = 1.2s Type 'hun");
    assert!(written.is_empty(), "the line waits for its end");
    written.extend(log.write(b"ter2' into Application\nt = 1.3s Tap"));
    written.extend(log.finish());
    assert_eq!(
        String::from_utf8(written).unwrap(),
        "t = 1.2s Type '${secrets.PASSWORD}' into Application\nt = 1.3s Tap"
    );
}

#[test]
fn whole_lines_are_written_at_once() {
    let mut log = RedactingLog::new(redaction());
    let written = log.write(b"one hunter2\ntwo\n");
    assert_eq!(
        String::from_utf8(written).unwrap(),
        "one ${secrets.PASSWORD}\ntwo\n"
    );
    assert_eq!(log.finish(), b"");
}

#[test]
fn a_line_without_an_end_is_written_once_its_too_long() {
    let mut log = RedactingLog::new(redaction());
    let written = log.write(&vec![b'x'; RedactingLog::MAX_LINE_LENGTH]);
    assert_eq!(written.len(), RedactingLog::MAX_LINE_LENGTH);
    assert_eq!(log.finish(), b"");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_started_processes_log_is_redacted() {
    let log = std::env::temp_dir().join(format!("crampet-redacting-{}.log", std::process::id()));
    let child = spike_processes::ProcessRunner::default()
        .start(
            &spike_processes::ProcessCommand::new(
                "/bin/sh",
                ["-c", "printf 'Type hun'; sleep 0.2; printf 'ter2\\nlast'"],
            ),
            Some(&log),
            &redaction(),
        )
        .unwrap();
    assert_eq!(child.wait_for_exit().await, 0);
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "Type ${secrets.PASSWORD}\nlast"
    );
    let _ = std::fs::remove_file(log);
}
