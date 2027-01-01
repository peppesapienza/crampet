//! `ProcessRunner`. Unix only: the tests run `/bin/sh`. Windows has its own cases in `tree.rs`,
//! and so do timeouts and cancellation, which are checked over a whole tree.
#![cfg(unix)]

use std::time::{Duration, Instant};

use crampet_primitives::SecretRedaction;
use crampet_primitives::error::Code;
use crampet_processes::{
    ProcessCommand, ProcessRunner, ProcessRunning, StopGrace, StreamingProcess,
};

const SIGINT: i32 = 2;
const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;

fn runner() -> ProcessRunner {
    ProcessRunner {
        kill_grace_period: Duration::from_secs(2),
        ..ProcessRunner::default()
    }
}

fn tool(path: &str, arguments: &[&str]) -> ProcessCommand {
    ProcessCommand::new(path, arguments.iter().copied())
}

fn temporary_file() -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    std::env::temp_dir().join(format!(
        "crampet-{}-{}.log",
        std::process::id(),
        nanos.as_nanos()
    ))
}

#[tokio::test(flavor = "multi_thread")]
async fn stdout_and_stderr_are_captured() {
    // When a child writes to both
    let output = runner()
        .run(
            &tool("/bin/sh", &["-c", "echo out; echo err >&2"]),
            None,
            true,
        )
        .await
        .unwrap();

    // Then each is kept apart
    assert_eq!(output.exit_code, 0);
    assert_eq!(output.stdout_text(), "out\n");
    assert_eq!(output.stderr_text(), "err\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_non_zero_exit_is_an_error_only_when_checked() {
    // Given a child that fails
    let command = tool("/bin/sh", &["-c", "echo boom >&2; exit 3"]);

    // When / Then a checked run is an error with its stderr
    let error = runner().run(&command, None, true).await.unwrap_err();
    assert_eq!(error.code, Code::ProcessFailed);
    assert!(
        error.message.contains("status 3: boom"),
        "{}",
        error.message
    );

    // And an unchecked one just reports the status
    let output = runner().run(&command, None, false).await.unwrap();
    assert_eq!(output.exit_code, 3);
    assert!(!output.succeeded());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_environment_is_merged_and_the_working_directory_set() {
    // Given an extra variable and a directory
    let mut command = tool(
        "/bin/sh",
        &["-c", r#"echo "$CRAMPET_TEST_VAR:$HOME:$(pwd -P)""#],
    );
    command
        .environment
        .insert("CRAMPET_TEST_VAR".into(), "42".into());
    let directory = std::env::temp_dir().canonicalize().unwrap();
    command.current_directory = Some(directory.clone());

    // When run
    let output = runner().run(&command, None, true).await.unwrap();

    // Then the child has both, and the inherited variables
    let home = std::env::var("HOME").unwrap_or_default();
    assert_eq!(
        output.stdout_text(),
        format!("42:{home}:{}\n", directory.display())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_environment_can_be_replaced() {
    // Given a command that inherits nothing
    let mut command = tool("/usr/bin/env", &[]);
    command.environment.insert("ONLY".into(), "this".into());
    command.inherits_environment = false;

    // When / Then the child has only what it was given
    assert_eq!(
        runner()
            .run(&command, None, true)
            .await
            .unwrap()
            .stdout_text(),
        "ONLY=this\n"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn output_larger_than_a_pipe_doesnt_deadlock() {
    // When a child fills both pipes
    let output = runner()
        .run(
            &tool(
                "/bin/sh",
                &[
                    "-c",
                    "head -c 1000000 /dev/zero; head -c 300000 /dev/zero >&2",
                ],
            ),
            Some(Duration::from_secs(20)),
            true,
        )
        .await
        .unwrap();

    // Then all of it arrives
    assert_eq!(output.stdout.len(), 1_000_000);
    assert_eq!(output.stderr.len(), 300_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_executable_is_process_failed() {
    // When there's no such tool
    let error = runner()
        .run(&tool("/nonexistent/tool", &[]), None, true)
        .await
        .unwrap_err();

    // Then it's `PROCESS_FAILED`
    assert_eq!(error.code, Code::ProcessFailed);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_started_process_writes_to_its_log_and_can_be_stopped() {
    // Given a started child that keeps running
    let log = temporary_file();
    let child = runner()
        .start(
            &tool(
                "/bin/sh",
                &["-c", "echo started; echo oops >&2; exec sleep 30"],
            ),
            Some(&log),
            &SecretRedaction::none(),
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while std::fs::read_to_string(&log).unwrap() != "started\noops\n" {
        assert!(Instant::now() < deadline, "the child wrote nothing");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(child.is_running());
    assert_eq!(
        child.wait_for_exit_timeout(Duration::from_millis(50)).await,
        None
    );

    // When terminated
    child.terminate();
    assert_eq!(child.wait_for_exit().await, 128 + SIGTERM);
    assert!(!child.is_running());
    assert_eq!(
        child.wait_for_exit_timeout(Duration::from_secs(1)).await,
        Some(128 + SIGTERM)
    );

    // Then its log has both streams
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "started\noops\n");
    let _ = std::fs::remove_file(log);
}

#[tokio::test(flavor = "multi_thread")]
async fn children_run_in_a_process_group_of_their_own() {
    // When a child reports its group
    let output = runner()
        .run(&tool("/bin/sh", &["-c", "ps -o pgid= -p $$"]), None, true)
        .await
        .unwrap();

    // Then it isn't ours, so a terminal's Ctrl-C misses it
    let group: i32 = output.stdout_text().trim().parse().unwrap();
    assert_ne!(group, rustix::process::getpgrp().as_raw_nonzero().get());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_started_process_reports_its_exit_code() {
    // Given a child that exits with 7
    let child = runner()
        .start(
            &tool("/bin/sh", &["-c", "exit 7"]),
            None,
            &SecretRedaction::none(),
        )
        .unwrap();

    // When / Then waiting gives it
    assert_eq!(child.wait_for_exit().await, 7);
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_ends_at_sigint_when_the_child_listens() {
    // Given a child that doesn't trap signals
    let child = runner()
        .start(&tool("/bin/sleep", &["30"]), None, &SecretRedaction::none())
        .unwrap();

    // When stopped
    child
        .stop_escalating(StopGrace {
            interrupt: Duration::from_secs(5),
            terminate: Duration::from_secs(5),
        })
        .await;

    // Then SIGINT was enough
    assert_eq!(child.wait_for_exit().await, 128 + SIGINT);
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_escalates_to_sigterm_then_sigkill() {
    // Given a child that ignores SIGINT
    let ignores_interrupt = start_trapping("INT").await;

    // When / Then SIGTERM stops it
    ignores_interrupt
        .stop_escalating(StopGrace {
            interrupt: Duration::from_millis(50),
            terminate: Duration::from_secs(5),
        })
        .await;
    assert_eq!(ignores_interrupt.wait_for_exit().await, 128 + SIGTERM);

    // And one that ignores SIGTERM too
    let ignores_both = start_trapping("INT TERM").await;

    // Then it takes SIGKILL
    ignores_both
        .stop_escalating(StopGrace {
            interrupt: Duration::from_millis(50),
            terminate: Duration::from_millis(50),
        })
        .await;
    assert_eq!(ignores_both.wait_for_exit().await, 128 + SIGKILL);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_streamed_process_delivers_stdout_lines_and_logs_stderr() {
    // Given a child writing JSON lines, one holding U+2028, and no final newline
    let errors = temporary_file();
    // U+2028 is valid unescaped inside a JSON string, so it must not split a line.
    let script = r#"printf '{"a":1}\n{"b":"x\342\200\250y"}\n'; echo oops >&2; printf 'tail'"#;
    let child = runner()
        .start_streaming(&tool("/bin/sh", &["-c", script]), Some(&errors))
        .unwrap();

    // When its lines are read
    let mut lines = child.take_lines().unwrap();
    let mut read = Vec::new();
    while let Some(line) = lines.next().await {
        read.push(line.unwrap());
    }

    // Then each is whole, and stderr is in the log
    assert_eq!(read, [r#"{"a":1}"#, "{\"b\":\"x\u{2028}y\"}", "tail"]);
    assert_eq!(child.wait_for_exit().await, 0);
    assert_eq!(std::fs::read_to_string(&errors).unwrap(), "oops\n");
    let _ = std::fs::remove_file(errors);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_interrupted_streamed_process_ends_its_lines() {
    // Given a streaming child that keeps running
    let child = runner()
        .start_streaming(&tool("/bin/sh", &["-c", "echo ready; exec sleep 30"]), None)
        .unwrap();
    let mut lines = child.take_lines().unwrap();
    assert_eq!(lines.next().await.unwrap().unwrap(), "ready");

    // When interrupted
    child.interrupt();

    // Then it exits and the lines end
    assert_eq!(child.wait_for_exit().await, 128 + SIGINT);
    assert!(lines.next().await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_streamed_line_over_the_limit_fails_and_stops_the_child() {
    // Given a line longer than the limit
    let runner = ProcessRunner {
        output_limit: 1024,
        ..ProcessRunner::default()
    };
    let child = runner
        .start_streaming(
            &tool(
                "/bin/sh",
                &[
                    "-c",
                    "head -c 4096 /dev/zero | tr '\\0' x; echo; exec sleep 30",
                ],
            ),
            None,
        )
        .unwrap();

    // When read
    let mut lines = child.take_lines().unwrap();
    let mut failure = None;
    while let Some(line) = lines.next().await {
        if let Err(error) = line {
            failure = Some(error);
        }
    }

    // Then it fails and the child is stopped
    assert_eq!(failure.unwrap().code, Code::ProcessFailed);
    assert_eq!(
        child.wait_for_exit_timeout(Duration::from_secs(5)).await,
        Some(128 + SIGTERM)
    );
}

#[test]
fn a_command_is_described_with_spaces_quoted() {
    // Given arguments with a space and an empty one
    let command = tool(
        "/usr/bin/xcrun",
        &["simctl", "install", "U", "/tmp/My App.app", ""],
    );

    // When / Then they're quoted
    assert_eq!(
        command.to_string(),
        "xcrun simctl install U '/tmp/My App.app' ''"
    );
}

/// A shell that ignores `signals`, returned once its trap is set.
async fn start_trapping(signals: &str) -> Box<dyn StreamingProcess> {
    let script = format!("trap '' {signals}; echo ready; while true; do sleep 0.1; done");
    let child = ProcessRunner::default()
        .start_streaming(&tool("/bin/sh", &["-c", &script]), None)
        .unwrap();
    let mut lines = child.take_lines().unwrap();
    while let Some(line) = lines.next().await {
        if line.unwrap() == "ready" {
            break;
        }
    }
    // Keep draining so the shell never blocks on stdout.
    tokio::spawn(async move { while lines.next().await.is_some() {} });
    child
}

#[tokio::test]
async fn a_detached_process_outlives_its_runtime_in_a_session_of_its_own() {
    // Given a child that writes its ids after a moment
    let folder = std::env::temp_dir().join(format!("crampet-detached-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (done, errors) = (folder.join("done"), folder.join("errors"));
    std::fs::write(&errors, "another's\n").unwrap();
    let script = format!(
        "echo starting >&2; sleep 0.3; ps -o pgid= -p $$ > '{0}.tmp'; echo $$ >> '{0}.tmp'; mv '{0}.tmp' '{0}'",
        done.display()
    );
    let command = ProcessCommand::new("/bin/sh", ["-c", &script]);

    // When it's started from a runtime that ends first
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(async { crampet_processes::start_detached(&command, &errors) })
            .unwrap();
        assert!(!folder.join("done").exists());
    })
    .join()
    .unwrap();

    // Then it still finishes, leading its own group
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !done.exists() {
        assert!(std::time::Instant::now() < deadline, "it was stopped");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let written = std::fs::read_to_string(&done).unwrap();
    let ids: Vec<&str> = written.split_whitespace().collect();
    assert_eq!(ids[0], ids[1], "it leads its own group");

    // And its stderr is appended to the log
    let errors = done.with_file_name("errors");
    assert_eq!(
        std::fs::read_to_string(errors).unwrap(),
        "another's\nstarting\n"
    );
    std::fs::remove_dir_all(done.parent().unwrap()).unwrap();
}

#[tokio::test]
async fn a_child_inherits_everything_but_the_secrets() {
    // Given a parent with `SECRET_` variables and look-alikes
    let parent = [
        ("SECRET_PIN", "1234"),
        ("SECRETARY", "kept"),
        ("secret_key", "kept"),
    ];
    if rerun_with("a_child_inherits_everything_but_the_secrets", &parent) {
        return;
    }
    let mut command = tool("/usr/bin/env", &[]);
    command
        .environment
        .insert("SECRET_GIVEN".to_owned(), "on purpose".to_owned());

    // When a child lists its environment
    let output = runner().run(&command, None, true).await.unwrap();

    // Then only the inherited secret is missing
    let environment = String::from_utf8(output.stdout).unwrap();
    assert!(!environment.contains("SECRET_PIN"));
    assert!(environment.contains("SECRETARY=kept"));
    assert!(environment.contains("secret_key=kept"));
    assert!(environment.contains("SECRET_GIVEN=on purpose"));
}

#[tokio::test]
async fn a_child_doesnt_inherit_the_variables_withheld_from_it() {
    // Given a parent with a variable to withhold
    let parent = [("WITHHELD_KEY", "1234"), ("OTHER_KEY", "kept")];
    if rerun_with(
        "a_child_doesnt_inherit_the_variables_withheld_from_it",
        &parent,
    ) {
        return;
    }
    let mut command = tool("/usr/bin/env", &[]);
    command.withheld_variables = &["WITHHELD_KEY"];

    // When a child lists its environment
    let output = runner().run(&command, None, true).await.unwrap();

    // Then it's missing and the rest is there
    let environment = String::from_utf8(output.stdout).unwrap();
    assert!(!environment.contains("WITHHELD_KEY"));
    assert!(environment.contains("OTHER_KEY=kept"));
}

/// Runs the test `name` again with `variables` set, as a test can't set its own environment
/// without `unsafe`. `false` in that second run.
fn rerun_with(name: &str, variables: &[(&str, &str)]) -> bool {
    if std::env::var_os("CRAMPET_TEST_RERUN").is_some() {
        return false;
    }
    let again = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("process_runner::{name}")])
        .env("CRAMPET_TEST_RERUN", "1")
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    assert!(again.status.success(), "{again:?}");
    let report = String::from_utf8_lossy(&again.stdout);
    assert!(report.contains("1 passed"), "{report}");
    true
}
