# Spike R1 — Stopping child processes on Unix and Windows (#272)

Date: 2026-12-05 · Rust 1.100.1 · macOS 27 (arm64) · Linux in `rust:1.100` (Debian, arm64) · Windows: compiled only.
Code: [`spikes/rust/processes/`](../../spikes/rust/processes) (its own Cargo workspace). Reproduce with
`cargo nextest run` there, and on Linux with
`docker run --rm --init -v "$PWD":/src:ro -w /src/spikes/rust/processes -e CARGO_TARGET_DIR=/tmp/target rust:1.100 cargo test`
(the target directory must not be on the bind mount: rustc died with SIGBUS mmapping objects there).

**Outcome: done on macOS and Linux; Windows compiles but has never run.**
- `Processes` ports to `tokio::process` plus `rustix` with all 24 Swift cases passing, on macOS and on Linux.
- Signalling the child's process group stops the whole tree: grandchildren, and grandchildren that ignore SIGTERM.
  This holds after a timeout, after an escalating stop, and when the `run` future is dropped. No process or zombie
  is left, given an init that reaps orphans (finding 4).
- **Today's Swift code signals only the child.** swift-subprocess' teardown and `Execution.send(signal:)` default to
  `toProcessGroup: false` (`Teardown.swift`), so a grandchild such as a backgrounded `sleep`, or anything `claude`
  or `xcodebuild` spawns, outlives a stop. That's a bug in the Swift tree, reported here and not fixed (D74). The
  Rust port signals the group, as the crate map (13 §4) and the issue ask.

## What was built
`ProcessRunner` (`run`, `start`, `start_streaming`), `RunningProcess` (`interrupt`, `terminate`, `kill`,
`wait_for_exit`, `wait_for_exit_timeout`, `stop_escalating`, `take_lines`), `ProcessCommand`, `ProcessOutput` and
`RedactingLog`, ported from `packages/core/Sources/Processes` with the same behaviour. `CrampetError` and
`SecretRedaction` are minimal stand-ins until `crampet-primitives` exists (#274). The rest is in `src/tree.rs`:
- **Unix:** each child leads a process group of its own (`Command::process_group(0)`), or a session when
  `detaches_from_terminal` is set (`setsid` in `pre_exec`). Every signal goes to the group
  (`rustix::process::kill_process_group`). The tree is gone when `test_kill_process_group` returns `ESRCH`.
  Unreaped zombies still count as members, so that also proves nothing is left to reap. Once the group has been seen
  empty, nothing more is sent to it, so a recycled group id can't be hit.
- **Windows:** the child is spawned with `CREATE_NEW_PROCESS_GROUP` and assigned to a Job Object with
  `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. Interrupt and terminate send `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT)` to its
  console group; kill is `TerminateJobObject`. "Gone" means the job reports `ActiveProcesses == 0`, and closing the
  job handle kills whatever is left.
- **Cancellation** means dropping the future. A guard in `run` sends SIGTERM to the tree and spawns a task that waits
  out the grace period, then sends SIGKILL. If the runtime shuts down before that, a `KillOnDrop` in the task kills the
  tree at once. `stop_escalating` runs in a spawned task, so dropping its future doesn't cut the grace period short.
  That's Rust's form of Swift's "ignores task cancellation".
- One task owns each child until it is reaped. It reports the exit code only after stdout is drained, as Swift's
  does, so a log or `lines` is complete when `wait_for_exit` returns.

## Parity with the Swift tests

Swift baseline: `swift test --package-path packages/core --filter ProcessesTests` passed 24 of 24 tests in 2 suites.
Rust: 31 tests (24 ports plus 7 new), all passing on macOS and on Linux with `--init`. No golden files apply to this
module.

| Swift test (`ProcessesTests`) | Rust test | macOS | Linux |
|---|---|---|---|
| `capturesStdoutAndStderr` | `process_runner::captures_stdout_and_stderr` | ✓ | ✓ |
| `echo` | `echo` | ✓ | ✓ |
| `nonZeroExitThrowsWhenChecked` | `non_zero_exit_throws_when_checked` | ✓ | ✓ |
| `mergesEnvironmentAndSetsTheWorkingDirectory` | `merges_environment_and_sets_the_working_directory` (the temporary directory, canonicalised, instead of macOS-only `/private/tmp`) | ✓ | ✓ |
| `canReplaceTheEnvironment` | `can_replace_the_environment` | ✓ | ✓ |
| `largeOutputDoesNotDeadlock` | `large_output_does_not_deadlock` | ✓ | ✓ |
| `timeoutStopsTheChildAndThrows` | `timeout_stops_the_child_and_throws` | ✓ | ✓ |
| `timeoutEscalatesToSigkill` | `timeout_escalates_to_sigkill` | ✓ | ✓ |
| `cancellationStopsTheChild` | `cancellation_stops_the_child` (aborting the task that polls `run`) | ✓ | ✓ |
| `missingExecutableIsProcessFailed` | `missing_executable_is_process_failed` | ✓ | ✓ |
| `startedProcessWritesToItsLogAndCanBeStopped` | `started_process_writes_to_its_log_and_can_be_stopped` | ✓ | ✓ |
| `childrenRunInAProcessGroupOfTheirOwn` | `children_run_in_a_process_group_of_their_own` | ✓ | ✓ |
| `startedProcessReportsItsExitCode` | `started_process_reports_its_exit_code` | ✓ | ✓ |
| `interruptSendsSigint` | `interrupt_sends_sigint` | ✓ | ✓ |
| `stoppingEndsAtSigintWhenTheChildListens` | `stopping_ends_at_sigint_when_the_child_listens` | ✓ | ✓ |
| `stoppingEscalatesToSigtermThenSigkill` | `stopping_escalates_to_sigterm_then_sigkill` | ✓ | ✓ |
| `streamedProcessDeliversStdoutLinesAndLogsStderr` | `streamed_process_delivers_stdout_lines_and_logs_stderr` | ✓ | ✓ |
| `streamedProcessStopsOnInterrupt` | `streamed_process_stops_on_interrupt` | ✓ | ✓ |
| `streamedLineOverTheLimitFailsAndStopsTheChild` | `streamed_line_over_the_limit_fails_and_stops_the_child` | ✓ | ✓ |
| `commandDescriptionQuotesArgumentsWithSpaces` | `command_description_quotes_arguments_with_spaces` | ✓ | ✓ |
| `aValueSplitAcrossChunksIsRedacted` (`RedactingLogTests`) | `redacting_log::a_value_split_across_chunks_is_redacted` | ✓ | ✓ |
| `wholeLinesAreWrittenAtOnce` | `whole_lines_are_written_at_once` | ✓ | ✓ |
| `aLineWithoutAnEndIsWrittenOnceItsTooLong` | `a_line_without_an_end_is_written_once_its_too_long` | ✓ | ✓ |
| `aStartedProcessesLogIsRedacted` | `a_started_processes_log_is_redacted` | ✓ | ✓ |
| — (new) | `tree::unix::timeout_stops_the_whole_tree` | ✓ | ✓ |
| — (new) | `timeout_kills_a_tree_that_ignores_sigterm` | ✓ | ✓ |
| — (new) | `dropping_the_future_stops_the_whole_tree` | ✓ | ✓ |
| — (new) | `dropping_the_future_kills_a_tree_that_ignores_sigterm` | ✓ | ✓ |
| — (new) | `stopping_escalates_until_the_grandchild_is_gone` (the child exits at SIGINT, but the grandchild ignores INT and TERM) | ✓ | ✓ |
| — (new) | `a_detached_child_leads_its_own_session_and_stops_with_its_tree` | ✓ | ✓ |
| — (new, Windows) | `tree::killing_stops_the_whole_job` (`cmd /c start /b ping … & ping …`) | compiled for `x86_64-pc-windows-msvc`, never run | |

The Swift tests run `/bin/sh`, so their ports are `#[cfg(unix)]`. On Windows, porting them needs `cmd`/PowerShell
equivalents, and that is part of `crampet-processes`.

## Findings
1. **The tree's grandchildren die; Swift's don't.** Each new tree test writes the child's and the grandchild's pids
   to a file and then checks that `kill(pid, 0)` and `kill(-pgid, 0)` both return `ESRCH`. A zombie answers
   `kill(pid, 0)`, so this also shows no zombie is left. With Swift's child-only signal, `sh -c 'sleep 100 & sleep 100'`
   leaves the backgrounded `sleep` running, reparented to init (`Teardown.swift` in swift-subprocess 0.x).
2. **`stop_escalating` now waits for the tree, not only for the child.** Each step (SIGINT, SIGTERM, SIGKILL)
   ends when the whole group is gone. In `stopping_escalates_until_the_grandchild_is_gone` the child exits at SIGINT,
   but the stop still escalates for the grandchild: 0.6 s with 300 ms grace periods. `wait_for_exit` still reports the
   child's own exit code, so 130 there, as in Swift.
3. **Timings** with grace periods of 0.2–2 s match Swift's: the whole suite takes 2.2 s on macOS and 2.9 s on Linux.
   A TERM-ignoring tree is gone within a few tens of ms of its grace period ending (0.83 s for a 0.5 s timeout plus a
   0.3 s grace period).
4. **Zombies need a reaping init (measured on Linux).** A killed grandchild has been reparented to PID 1, and PID 1
   has to reap it. When cargo ran as PID 1 in the container, without `docker run --init`, nothing reaped it, the group
   never emptied, and the first version's unbounded wait after SIGKILL hung forever. The spike now waits at most 1 s
   after SIGKILL (`KILL_SETTLE`): the child itself is our own and is always reaped. Without `--init`, 6 of the 7 tree
   tests fail on purpose: each leaves exactly one `Z` zombie owned by PID 1. launchd, systemd and `tini` all reap, so
   only a container run without an init sees this. Linux CI runs the tests with `--init`.
5. **`unsafe` is needed in two places.** One is `pre_exec(setsid)` for `detaches_from_terminal`, because std's
   `CommandExt::setsid` is unstable. The other is every Windows FFI call (`windows-sys`). The workspace sets
   `unsafe_code = "deny"`, so `crampet-processes` needs a scoped `#[allow(unsafe_code)]` on those two modules (see
   the decisions below).
6. **Exit codes on Windows aren't 128 + signal.** A tree killed through its job exits with the code given to
   `TerminateJobObject` (1 in the spike). Any caller or test that compares against `128 + SIGINT/SIGTERM/SIGKILL` needs a per-OS
   notion of "stopped by us".
7. **Leaving the module for later:** the `ProcessRunning` trait. The spike has one concrete `RunningProcess` type,
   with `take_lines` standing in for `StreamingProcess`. The crate needs the trait so that tests can use a fake (13 §5).

## Windows open items (need a real Windows run)
- Run `killing_stops_the_whole_job` and the ports of the 24 tests with `cmd`/PowerShell children.
- **Assignment race:** a child is assigned to the job right after `spawn`, so anything it starts before that escapes
  the job. Closing the gap means spawning suspended (`CREATE_SUSPENDED`, then resuming the main thread, whose handle
  std doesn't expose) or `PROC_THREAD_ATTRIBUTE_JOB_LIST`. Both need our own `CreateProcessW`, or a crate such as
  `process-wrap`, which isn't in ADR-0018.
- **Graceful stop:** `CTRL_BREAK_EVENT` only reaches a child that shares our console. The GPUI app has none, so on
  Windows the app's "interrupt" may do nothing, and the stop would fall through to `TerminateJobObject` after the
  grace period. Check how `claude` (Node) reacts to CTRL_BREAK: `ClaudeCodeCLI` relies on SIGINT ending a turn
  cleanly with its result and cost.
- Whether `KILL_ON_JOB_CLOSE` is enough when Crampet itself crashes (the job handle closes when the process dies, so
  it should be).

## Recommendation for `crampet-processes`
- Keep the spike's design: `tokio::process`, a process group per child on Unix and a Job Object on Windows, and every
  stop going to the whole tree. Waits are tree-aware, and the wait after SIGKILL is bounded.
- **Crates (ADR-0018):** confirmed `tokio` 1.54 (`process`, `io-util`, `rt`, `sync`, `time`), and `rustix` 1.1
  (`process`) on Unix. Add `windows-sys` 0.61 (`Win32_System_JobObjects`, `Win32_System_Console`,
  `Win32_System_Threading`, `Win32_Foundation`, `Win32_Security`) on Windows. No other dependency was needed.
- Port the 24 tests as above. Keep the 7 tree tests, with Windows versions of them, and run Linux CI with `--init`.

## Decisions for the owner
- **Signalling the whole tree changes behaviour.** The port stops children that the Swift build leaves running
  (finding 1). The issue asks for it; confirm it, and whether the Swift tree gets the same fix (`toProcessGroup: true`)
  or stays frozen with the leak.
- **`unsafe` in `crampet-processes`:** a module-scoped `#[allow(unsafe_code)]` for `setsid` and the Windows FFI, or a
  third-party crate that hides it (`process-wrap`).
