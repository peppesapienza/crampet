//! New for #272: a whole tree (child + grandchild) is gone after each way of stopping it, with no
//! zombie left. Swift has no counterpart: it signals only the child.

use std::time::Duration;

use spike_processes::ProcessRunner;

#[cfg(unix)]
mod unix {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use rustix::io::Errno;
    use rustix::process::{Pid, test_kill_process, test_kill_process_group};
    use spike_processes::{Code, ProcessCommand, ProcessRunner, SecretRedaction};

    /// A shell that writes its pid and a grandchild's to a file, then keeps running. `grandchild`
    /// is started in the background, `rest` runs in the foreground.
    fn tree(grandchild: &str, rest: &str) -> (ProcessCommand, PathBuf) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        let pids = std::env::temp_dir().join(format!("crampet-tree-{}.pids", nanos.as_nanos()));
        let script = format!(
            "{grandchild} & echo $! > '{p}.tmp'; echo $$ >> '{p}.tmp'; mv '{p}.tmp' '{p}'; {rest}",
            p = pids.display()
        );
        (
            ProcessCommand::new("/bin/sh", ["-c", script.as_str()]),
            pids,
        )
    }

    /// The grandchild's pid then the child's, once the script has written them.
    async fn read_pids(file: &Path) -> Vec<Pid> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(text) = std::fs::read_to_string(file) {
                let _ = std::fs::remove_file(file);
                return text
                    .lines()
                    .map(|l| Pid::from_raw(l.trim().parse().unwrap()).unwrap())
                    .collect();
            }
            assert!(
                Instant::now() < deadline,
                "the script didn't write its pids"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// No process, zombie included (`kill(pid, 0)` succeeds on a zombie), with this pid, and no
    /// process left in the child's group.
    fn gone(pids: &[Pid]) -> bool {
        pids.iter()
            .all(|&pid| test_kill_process(pid) == Err(Errno::SRCH))
            && test_kill_process_group(pids[1]) == Err(Errno::SRCH)
    }

    async fn assert_gone_within(pids: &[Pid], within: Duration) {
        let deadline = Instant::now() + within;
        while !gone(pids) {
            assert!(
                Instant::now() < deadline,
                "left behind: {pids:?} ({})",
                ps(pids)
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn ps(pids: &[Pid]) -> String {
        let list: Vec<String> = pids
            .iter()
            .map(|p| p.as_raw_nonzero().to_string())
            .collect();
        let output = std::process::Command::new("ps")
            .args(["-o", "pid,ppid,pgid,stat,command", "-p", &list.join(",")])
            .output();
        output.map_or_else(
            |_| String::new(),
            |o| String::from_utf8_lossy(&o.stdout).into_owned(),
        )
    }

    fn runner(grace: Duration) -> ProcessRunner {
        ProcessRunner {
            kill_grace_period: grace,
            ..ProcessRunner::default()
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn timeout_stops_the_whole_tree() {
        let (command, file) = tree("sleep 100", "sleep 100");
        let run = tokio::spawn(async move {
            runner(Duration::from_secs(2))
                .run(&command, Some(Duration::from_millis(500)), true)
                .await
        });
        let pids = read_pids(&file).await;
        assert_eq!(run.await.unwrap().unwrap_err().code, Code::Timeout);
        // `run` returns once the tree is gone.
        assert!(gone(&pids), "{}", ps(&pids));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn timeout_kills_a_tree_that_ignores_sigterm() {
        let (command, file) = tree("sleep 100", "while true; do sleep 0.1; done");
        let command = ProcessCommand {
            arguments: vec![
                "-c".into(),
                format!("trap '' TERM; {}", command.arguments[1]),
            ],
            ..command
        };
        let started = Instant::now();
        let run = tokio::spawn(async move {
            runner(Duration::from_millis(300))
                .run(&command, Some(Duration::from_millis(500)), true)
                .await
        });
        let pids = read_pids(&file).await;
        assert_eq!(run.await.unwrap().unwrap_err().code, Code::Timeout);
        assert!(gone(&pids), "{}", ps(&pids));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn dropping_the_future_stops_the_whole_tree() {
        let (command, file) = tree("sleep 100", "sleep 100");
        let run = tokio::spawn(async move {
            runner(Duration::from_secs(2))
                .run(&command, None, true)
                .await
        });
        let pids = read_pids(&file).await;
        run.abort();
        assert!(run.await.unwrap_err().is_cancelled());
        assert_gone_within(&pids, Duration::from_secs(2)).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn dropping_the_future_kills_a_tree_that_ignores_sigterm() {
        let (command, file) = tree("sleep 100", "while true; do sleep 0.1; done");
        let command = ProcessCommand {
            arguments: vec![
                "-c".into(),
                format!("trap '' TERM; {}", command.arguments[1]),
            ],
            ..command
        };
        let run = tokio::spawn(async move {
            runner(Duration::from_millis(300))
                .run(&command, None, true)
                .await
        });
        let pids = read_pids(&file).await;
        run.abort();
        let _ = run.await;
        assert_gone_within(&pids, Duration::from_secs(3)).await;
    }

    /// The child exits at SIGINT but its grandchild ignores INT and TERM: the stop goes on to
    /// SIGKILL for the grandchild rather than return when the child is gone.
    #[tokio::test(flavor = "multi_thread")]
    async fn stopping_escalates_until_the_grandchild_is_gone() {
        let (command, file) = tree(
            "sh -c \"trap '' INT TERM; exec sleep 100\"",
            "exec sleep 100",
        );
        let child = runner(Duration::from_secs(2))
            .start(&command, None, &SecretRedaction::default())
            .unwrap();
        let pids = read_pids(&file).await;
        // Let the grandchild set its trap.
        tokio::time::sleep(Duration::from_millis(200)).await;
        let started = Instant::now();
        child
            .stop_escalating(Duration::from_millis(300), Duration::from_millis(300))
            .await;
        assert_eq!(
            child.wait_for_exit().await,
            128 + 2,
            "the child stopped at SIGINT"
        );
        assert!(gone(&pids), "{}", ps(&pids));
        assert!(child.is_tree_gone());
        assert!(
            started.elapsed() >= Duration::from_millis(600),
            "it waited for the grandchild"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_detached_child_leads_its_own_session_and_stops_with_its_tree() {
        let (command, file) = tree("sleep 100", "ps -o sess= -p $$ > /dev/null; exec sleep 100");
        let command = ProcessCommand {
            detaches_from_terminal: true,
            ..command
        };
        let child = runner(Duration::from_secs(2))
            .start(&command, None, &SecretRedaction::default())
            .unwrap();
        let pids = read_pids(&file).await;
        assert_eq!(rustix::process::getsid(Some(pids[1])).unwrap(), pids[1]);
        child
            .stop_escalating(Duration::from_secs(2), Duration::from_secs(2))
            .await;
        assert!(gone(&pids), "{}", ps(&pids));
    }
}

/// Compiled with `cargo check --tests --target x86_64-pc-windows-msvc`; never run (#272's open
/// items).
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn killing_stops_the_whole_job() {
    use spike_processes::{ProcessCommand, SecretRedaction};
    let command = ProcessCommand::new(
        "cmd.exe",
        [
            "/c",
            "start /b ping -n 100 127.0.0.1 >nul & ping -n 100 127.0.0.1",
        ],
    );
    let child = ProcessRunner::default()
        .start(&command, None, &SecretRedaction::default())
        .unwrap();
    child
        .stop_escalating(Duration::from_millis(500), Duration::from_millis(500))
        .await;
    assert!(child.is_tree_gone());
}

#[cfg(unix)]
#[test]
fn windows_test_is_compiled_on_windows_only() {
    let _ = (ProcessRunner::default(), Duration::ZERO);
}
