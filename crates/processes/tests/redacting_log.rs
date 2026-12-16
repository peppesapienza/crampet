//! Redacting a real process's log; the other cases are unit tests in `src/redacting_log.rs`.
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

#[tokio::test(flavor = "multi_thread")]
async fn a_running_processs_output_moves_to_another_file() {
    let log = |name: &str| {
        std::env::temp_dir().join(format!("crampet-{name}-{}.log", std::process::id()))
    };
    let (first, second, switched) = (log("first"), log("second"), log("switched"));
    let child = ProcessRunner::default()
        .start(
            &ProcessCommand::new(
                "/bin/sh",
                [
                    "-c",
                    "echo one; while [ ! -e \"$0\" ]; do sleep 0.02; done; echo two",
                    &switched.to_string_lossy(),
                ],
            ),
            Some(&first),
            &SecretRedaction::none(),
        )
        .unwrap();
    while std::fs::read_to_string(&first).unwrap().is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    child
        .redirect_output(Some(&second), &SecretRedaction::none())
        .unwrap();
    std::fs::write(&switched, "").unwrap();
    assert_eq!(child.wait_for_exit().await, 0);

    assert_eq!(std::fs::read_to_string(&first).unwrap(), "one\n");
    assert_eq!(std::fs::read_to_string(&second).unwrap(), "two\n");
    for file in [first, second, switched] {
        let _ = std::fs::remove_file(file);
    }
}
