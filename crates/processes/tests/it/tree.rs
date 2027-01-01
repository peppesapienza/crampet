//! New with D75: a whole tree (child + grandchild) is gone after each way of stopping it, with no
//! zombie left.
//!
//! On Linux these need a PID 1 that reaps orphans (`docker run --init`): a killed grandchild is
//! reparented to it and stays a zombie in the group otherwise (docs/spikes/08-rust-processes.md).

#[cfg(unix)]
mod unix {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use crampet_primitives::SecretRedaction;
    use crampet_primitives::error::Code;
    use crampet_processes::{ProcessCommand, ProcessRunner, ProcessRunning, StopGrace};
    use rustix::io::Errno;
    use rustix::process::{Pid, test_kill_process, test_kill_process_group};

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
    async fn a_timeout_stops_the_whole_tree() {
        // Given a child and grandchild that keep running
        let (command, file) = tree("sleep 100", "sleep 100");

        // When the run times out
        let run = tokio::spawn(async move {
            runner(Duration::from_secs(2))
                .run(&command, Some(Duration::from_millis(500)), true)
                .await
        });
        let pids = read_pids(&file).await;

        // Then the tree is gone by the time `run` returns
        assert_eq!(run.await.unwrap().unwrap_err().code, Code::Timeout);
        assert!(gone(&pids), "{}", ps(&pids));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_timeout_kills_a_tree_that_ignores_sigterm() {
        // Given a tree that ignores SIGTERM
        let (command, file) = tree("sleep 100", "while true; do sleep 0.1; done");
        let command = ProcessCommand {
            arguments: vec![
                "-c".into(),
                format!("trap '' TERM; {}", command.arguments[1]),
            ],
            ..command
        };

        // When the run times out
        let started = Instant::now();
        let run = tokio::spawn(async move {
            runner(Duration::from_millis(300))
                .run(&command, Some(Duration::from_millis(500)), true)
                .await
        });
        let pids = read_pids(&file).await;

        // Then it's killed after the grace
        assert_eq!(run.await.unwrap().unwrap_err().code, Code::Timeout);
        assert!(gone(&pids), "{}", ps(&pids));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn dropping_the_future_stops_the_whole_tree() {
        // Given a running tree
        let (command, file) = tree("sleep 100", "sleep 100");
        // The window covers SIGKILL too: a SIGTERM that lands while the shell is still forking its
        // foreground `sleep` can miss the new process (2 failures in 12 runs on macOS, each at
        // exactly the grace period), and the kill after the grace takes it.
        let run = tokio::spawn(async move {
            runner(Duration::from_millis(500))
                .run(&command, None, true)
                .await
        });
        let pids = read_pids(&file).await;

        // When the run is cancelled
        run.abort();

        // Then the tree goes
        assert!(run.await.unwrap_err().is_cancelled());
        assert_gone_within(&pids, Duration::from_secs(2)).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn dropping_the_future_kills_a_tree_that_ignores_sigterm() {
        // Given a tree that ignores SIGTERM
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

        // When the run is cancelled
        run.abort();
        let _ = run.await;

        // Then it's killed
        assert_gone_within(&pids, Duration::from_secs(3)).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stopping_escalates_until_the_grandchild_is_gone() {
        // Given a child that stops at SIGINT and a grandchild that ignores INT and TERM
        let (command, file) = tree(
            "sh -c \"trap '' INT TERM; exec sleep 100\"",
            "exec sleep 100",
        );
        let child = runner(Duration::from_secs(2))
            .start(&command, None, &SecretRedaction::none())
            .unwrap();
        let pids = read_pids(&file).await;
        // Let the grandchild set its trap.
        tokio::time::sleep(Duration::from_millis(200)).await;

        // When the child is stopped
        let started = Instant::now();
        child
            .stop_escalating(StopGrace {
                interrupt: Duration::from_millis(300),
                terminate: Duration::from_millis(300),
            })
            .await;

        // Then the stop goes on to SIGKILL for the grandchild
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
        // Given a child detached from the terminal
        let (command, file) = tree("sleep 100", "ps -o sess= -p $$ > /dev/null; exec sleep 100");
        let command = ProcessCommand {
            detaches_from_terminal: true,
            ..command
        };
        let child = runner(Duration::from_secs(2))
            .start(&command, None, &SecretRedaction::none())
            .unwrap();
        let pids = read_pids(&file).await;

        // When / Then it leads its session
        assert_eq!(rustix::process::getsid(Some(pids[1])).unwrap(), pids[1]);

        // And stopping it takes the tree
        child
            .stop_escalating(StopGrace {
                interrupt: Duration::from_millis(200),
                terminate: Duration::from_secs(2),
            })
            .await;
        assert!(gone(&pids), "{}", ps(&pids));
    }
}

/// Compiled for `x86_64-pc-windows-msvc` and run by rust.yml's Windows job (#272).
#[cfg(windows)]
mod windows {
    use std::time::{Duration, Instant};

    use crampet_primitives::SecretRedaction;
    use crampet_primitives::error::Code;
    use crampet_processes::{ProcessCommand, ProcessRunner, ProcessRunning, StopGrace};

    /// `cmd` with a `ping` in the background (the grandchild) and one in the foreground.
    fn tree() -> ProcessCommand {
        ProcessCommand::new(
            "cmd.exe",
            [
                "/c",
                "start /b ping -n 100 127.0.0.1 >nul & ping -n 100 127.0.0.1 >nul",
            ],
        )
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stdout_is_captured() {
        // When a child writes a line
        let output = ProcessRunner::default()
            .run(
                &ProcessCommand::new("cmd.exe", ["/c", "echo out"]),
                None,
                true,
            )
            .await
            .unwrap();

        // Then it's captured
        assert_eq!(output.stdout_text(), "out\r\n");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stopping_takes_the_whole_job() {
        // Given a child with a grandchild
        let child = ProcessRunner::default()
            .start(&tree(), None, &SecretRedaction::none())
            .unwrap();

        // When stopped
        child
            .stop_escalating(StopGrace {
                interrupt: Duration::from_millis(500),
                terminate: Duration::from_millis(500),
            })
            .await;

        // Then the job is empty
        assert!(child.is_tree_gone());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_timeout_stops_the_whole_job() {
        // Given a short grace
        let started = Instant::now();
        let runner = ProcessRunner {
            kill_grace_period: Duration::from_millis(500),
            ..ProcessRunner::default()
        };

        // When the run times out
        let error = runner
            .run(&tree(), Some(Duration::from_millis(500)), true)
            .await
            .unwrap_err();

        // Then it returns without waiting for the pings
        assert_eq!(error.code, Code::Timeout);
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
