//! `ProcessRunner`. Unix only: the tests run `/bin/sh`. Windows has its own cases in `tree.rs`.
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
async fn captures_stdout_and_stderr() {
    let output = runner()
        .run(
            &tool("/bin/sh", &["-c", "echo out; echo err >&2"]),
            None,
            true,
        )
        .await
        .unwrap();
    assert_eq!(output.exit_code, 0);
    assert_eq!(output.stdout_text(), "out\n");
    assert_eq!(output.stderr_text(), "err\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn echo() {
    let output = runner()
        .run(&tool("/bin/echo", &["hello", "world"]), None, true)
        .await
        .unwrap();
    assert_eq!(output.stdout_text(), "hello world\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn non_zero_exit_throws_when_checked() {
    let command = tool("/bin/sh", &["-c", "echo boom >&2; exit 3"]);
    let error = runner().run(&command, None, true).await.unwrap_err();
    assert_eq!(error.code, Code::ProcessFailed);
    assert!(
        error.message.contains("status 3: boom"),
        "{}",
        error.message
    );

    let output = runner().run(&command, None, false).await.unwrap();
    assert_eq!(output.exit_code, 3);
    assert!(!output.succeeded());
}

#[tokio::test(flavor = "multi_thread")]
async fn merges_environment_and_sets_the_working_directory() {
    let mut command = tool(
        "/bin/sh",
        &["-c", r#"echo "$CRAMPET_TEST_VAR:$HOME:$(pwd -P)""#],
    );
    command
        .environment
        .insert("CRAMPET_TEST_VAR".into(), "42".into());
    // `/private/tmp` in Swift, which is macOS-only.
    let directory = std::env::temp_dir().canonicalize().unwrap();
    command.current_directory = Some(directory.clone());
    let output = runner().run(&command, None, true).await.unwrap();
    let home = std::env::var("HOME").unwrap_or_default();
    assert_eq!(
        output.stdout_text(),
        format!("42:{home}:{}\n", directory.display())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn can_replace_the_environment() {
    let mut command = tool("/usr/bin/env", &[]);
    command.environment.insert("ONLY".into(), "this".into());
    command.inherits_environment = false;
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
async fn large_output_does_not_deadlock() {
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
    assert_eq!(output.stdout.len(), 1_000_000);
    assert_eq!(output.stderr.len(), 300_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn timeout_stops_the_child_and_throws() {
    let start = Instant::now();
    let error = runner()
        .run(
            &tool("/bin/sleep", &["30"]),
            Some(Duration::from_millis(300)),
            true,
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Timeout);
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[tokio::test(flavor = "multi_thread")]
async fn timeout_escalates_to_sigkill() {
    let start = Instant::now();
    let command = tool(
        "/bin/sh",
        &["-c", "trap '' TERM; while true; do sleep 0.1; done"],
    );
    let runner = ProcessRunner {
        kill_grace_period: Duration::from_millis(300),
        ..ProcessRunner::default()
    };
    let error = runner
        .run(&command, Some(Duration::from_millis(200)), true)
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Timeout);
    assert!(start.elapsed() < Duration::from_secs(5));
}

/// Cancellation is dropping the future (here, by aborting the task that polls it).
#[tokio::test(flavor = "multi_thread")]
async fn cancellation_stops_the_child() {
    let start = Instant::now();
    let task = tokio::spawn(async { runner().run(&tool("/bin/sleep", &["30"]), None, true).await });
    tokio::time::sleep(Duration::from_millis(200)).await;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_executable_is_process_failed() {
    let error = runner()
        .run(&tool("/nonexistent/tool", &[]), None, true)
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::ProcessFailed);
}

#[tokio::test(flavor = "multi_thread")]
async fn started_process_writes_to_its_log_and_can_be_stopped() {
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
    assert!(child.is_running());
    assert_eq!(
        child
            .wait_for_exit_timeout(Duration::from_millis(300))
            .await,
        None
    );

    child.terminate();
    assert_eq!(child.wait_for_exit().await, 128 + SIGTERM);
    assert!(!child.is_running());
    assert_eq!(
        child.wait_for_exit_timeout(Duration::from_secs(1)).await,
        Some(128 + SIGTERM)
    );
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "started\noops\n");
    let _ = std::fs::remove_file(log);
}

/// A terminal's Ctrl-C goes to its foreground process group: crampet's, which children leave.
#[tokio::test(flavor = "multi_thread")]
async fn children_run_in_a_process_group_of_their_own() {
    let output = runner()
        .run(&tool("/bin/sh", &["-c", "ps -o pgid= -p $$"]), None, true)
        .await
        .unwrap();
    let group: i32 = output.stdout_text().trim().parse().unwrap();
    assert_ne!(group, rustix::process::getpgrp().as_raw_nonzero().get());
}

#[tokio::test(flavor = "multi_thread")]
async fn started_process_reports_its_exit_code() {
    let child = runner()
        .start(
            &tool("/bin/sh", &["-c", "exit 7"]),
            None,
            &SecretRedaction::none(),
        )
        .unwrap();
    assert_eq!(child.wait_for_exit().await, 7);
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupt_sends_sigint() {
    let child = runner()
        .start(&tool("/bin/sleep", &["30"]), None, &SecretRedaction::none())
        .unwrap();
    child.interrupt();
    assert_eq!(child.wait_for_exit().await, 128 + SIGINT);
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_ends_at_sigint_when_the_child_listens() {
    let child = runner()
        .start(&tool("/bin/sleep", &["30"]), None, &SecretRedaction::none())
        .unwrap();
    child
        .stop_escalating(StopGrace {
            interrupt: Duration::from_secs(5),
            terminate: Duration::from_secs(5),
        })
        .await;
    assert_eq!(child.wait_for_exit().await, 128 + SIGINT);
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_escalates_to_sigterm_then_sigkill() {
    let ignores_interrupt = start_trapping("INT").await;
    ignores_interrupt
        .stop_escalating(StopGrace {
            interrupt: Duration::from_millis(200),
            terminate: Duration::from_secs(5),
        })
        .await;
    assert_eq!(ignores_interrupt.wait_for_exit().await, 128 + SIGTERM);

    let ignores_both = start_trapping("INT TERM").await;
    ignores_both
        .stop_escalating(StopGrace {
            interrupt: Duration::from_millis(200),
            terminate: Duration::from_millis(200),
        })
        .await;
    assert_eq!(ignores_both.wait_for_exit().await, 128 + SIGKILL);
}

#[tokio::test(flavor = "multi_thread")]
async fn streamed_process_delivers_stdout_lines_and_logs_stderr() {
    let errors = temporary_file();
    // U+2028 is valid unescaped inside a JSON string, so it must not split a line.
    let script = r#"printf '{"a":1}\n{"b":"x\342\200\250y"}\n'; echo oops >&2; printf 'tail'"#;
    let child = runner()
        .start_streaming(&tool("/bin/sh", &["-c", script]), Some(&errors))
        .unwrap();
    let mut lines = child.take_lines().unwrap();
    let mut read = Vec::new();
    while let Some(line) = lines.next().await {
        read.push(line.unwrap());
    }
    assert_eq!(read, [r#"{"a":1}"#, "{\"b\":\"x\u{2028}y\"}", "tail"]);
    assert_eq!(child.wait_for_exit().await, 0);
    assert_eq!(std::fs::read_to_string(&errors).unwrap(), "oops\n");
    let _ = std::fs::remove_file(errors);
}

#[tokio::test(flavor = "multi_thread")]
async fn streamed_process_stops_on_interrupt() {
    let child = runner()
        .start_streaming(&tool("/bin/sh", &["-c", "echo ready; exec sleep 30"]), None)
        .unwrap();
    let mut lines = child.take_lines().unwrap();
    assert_eq!(lines.next().await.unwrap().unwrap(), "ready");

    child.interrupt();
    assert_eq!(child.wait_for_exit().await, 128 + SIGINT);
    assert!(lines.next().await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn streamed_line_over_the_limit_fails_and_stops_the_child() {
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
    let mut lines = child.take_lines().unwrap();
    let mut failure = None;
    while let Some(line) = lines.next().await {
        if let Err(error) = line {
            failure = Some(error);
        }
    }
    assert_eq!(failure.unwrap().code, Code::ProcessFailed);
    assert_eq!(
        child.wait_for_exit_timeout(Duration::from_secs(5)).await,
        Some(128 + SIGTERM)
    );
}

#[test]
fn command_description_quotes_arguments_with_spaces() {
    let command = tool(
        "/usr/bin/xcrun",
        &["simctl", "install", "U", "/tmp/My App.app", ""],
    );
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
    // Keep draining, as Swift's buffered `lines` does, so the shell never blocks on stdout.
    tokio::spawn(async move { while lines.next().await.is_some() {} });
    child
}

#[tokio::test]
async fn a_detached_process_outlives_its_runtime_in_a_session_of_its_own() {
    let folder = std::env::temp_dir().join(format!("crampet-detached-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (done, errors) = (folder.join("done"), folder.join("errors"));
    std::fs::write(&errors, "another's\n").unwrap();
    let script = format!(
        "echo starting >&2; sleep 0.3; ps -o pgid= -p $$ > '{0}.tmp'; echo $$ >> '{0}.tmp'; mv '{0}.tmp' '{0}'",
        done.display()
    );
    let command = ProcessCommand::new("/bin/sh", ["-c", &script]);

    std::thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(async { crampet_processes::start_detached(&command, &errors) })
            .unwrap();
        assert!(!folder.join("done").exists());
    })
    .join()
    .unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !done.exists() {
        assert!(std::time::Instant::now() < deadline, "it was stopped");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let written = std::fs::read_to_string(&done).unwrap();
    let ids: Vec<&str> = written.split_whitespace().collect();
    assert_eq!(ids[0], ids[1], "it leads its own group");
    let errors = done.with_file_name("errors");
    assert_eq!(
        std::fs::read_to_string(errors).unwrap(),
        "another's\nstarting\n"
    );
    std::fs::remove_dir_all(done.parent().unwrap()).unwrap();
}

/// Runs itself again with a secret, as a test can't set its own environment without `unsafe`.
#[tokio::test]
async fn a_child_inherits_everything_but_the_secrets() {
    const NAME: &str = "a_child_inherits_everything_but_the_secrets";
    if std::env::var_os("CRAMPET_TEST_RERUN").is_none() {
        let again = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME])
            .env("CRAMPET_TEST_RERUN", "1")
            .env("SECRET_PIN", "1234")
            .env("SECRETARY", "kept")
            .env("secret_key", "kept")
            .output()
            .unwrap();
        assert!(again.status.success(), "{again:?}");
        return;
    }
    let mut command = tool("/usr/bin/env", &[]);
    command
        .environment
        .insert("SECRET_GIVEN".to_owned(), "on purpose".to_owned());

    let output = runner().run(&command, None, true).await.unwrap();

    let environment = String::from_utf8(output.stdout).unwrap();
    assert!(!environment.contains("SECRET_PIN"));
    assert!(environment.contains("SECRETARY=kept"));
    assert!(environment.contains("secret_key=kept"));
    assert!(environment.contains("SECRET_GIVEN=on purpose"));
}

#[tokio::test]
async fn a_child_doesnt_inherit_the_variables_withheld_from_it() {
    const NAME: &str = "a_child_doesnt_inherit_the_variables_withheld_from_it";
    if std::env::var_os("CRAMPET_TEST_RERUN").is_none() {
        let again = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME])
            .env("CRAMPET_TEST_RERUN", "1")
            .env("WITHHELD_KEY", "1234")
            .env("OTHER_KEY", "kept")
            .output()
            .unwrap();
        assert!(again.status.success(), "{again:?}");
        return;
    }
    let mut command = tool("/usr/bin/env", &[]);
    command.withheld_variables = &["WITHHELD_KEY"];

    let output = runner().run(&command, None, true).await.unwrap();

    let environment = String::from_utf8(output.stdout).unwrap();
    assert!(!environment.contains("WITHHELD_KEY"));
    assert!(environment.contains("OTHER_KEY=kept"));
}
