//! `RedactingLogTests.swift`'s process case; the others are unit tests in `src/redacting_log.rs`.
#![cfg(unix)]

use crampet_primitives::SecretRedaction;
use crampet_processes::{ProcessCommand, ProcessRunner, ProcessRunning};

#[tokio::test(flavor = "multi_thread")]
async fn a_started_processes_log_is_redacted() {
    let log = std::env::temp_dir().join(format!("crampet-redacting-{}.log", std::process::id()));
    let child = ProcessRunner::default()
        .start(
            &ProcessCommand::new(
                "/bin/sh",
                ["-c", "printf 'Type hun'; sleep 0.2; printf 'ter2\\nlast'"],
            ),
            Some(&log),
            &SecretRedaction::new([("PASSWORD", "hunter2")]),
        )
        .unwrap();
    assert_eq!(child.wait_for_exit().await, 0);
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "Type ${secrets.PASSWORD}\nlast"
    );
    let _ = std::fs::remove_file(log);
}
