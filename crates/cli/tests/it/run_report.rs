use std::collections::VecDeque;
use std::time::{Duration, SystemTime};

use crampet_cli::report::{EntrySource, RunReport};
use crampet_device::AppState;
use crampet_engine::SessionFiles;
use crampet_engine::session_event::{FlowRecord, LogLevel, SkippedFlow, StepRecord};
use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};

use crampet_execution::{RunResultStatus, StepPath, StepStatus};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};

fn folder() -> SessionFiles {
    SessionFiles::new("/tmp/sessions/S1")
}

/// A file the session keeps as evidence, as the report spells it: joined to the session's
/// `artifacts` with the host's separator (`\` on Windows), the evidence's own `/` kept.
fn evidence(relative: &str) -> String {
    folder().artifacts().join(relative).display().to_string()
}

/// An evidence folder: as `evidence`, then the `/` that marks a folder.
fn evidence_folder(relative: &str) -> String {
    format!("{}/", evidence(relative))
}

/// The session's folder as the report ends it, with the host's separator.
fn session() -> String {
    format!("/tmp/sessions/S1{}", std::path::MAIN_SEPARATOR)
}

/// Foundation's reference date, 2001-01-01, plus `seconds`.
fn reference(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(978_307_200 + seconds)
}

fn entry(event: SessionEvent) -> SessionEntry {
    SessionEntry {
        seq: 1,
        at: reference(0),
        event,
    }
}

fn state(state: SessionState) -> SessionEvent {
    SessionEvent::state_changed(state)
}

fn errored(error: CrampetError) -> SessionEvent {
    SessionEvent::StateChanged {
        state: SessionState::Error,
        error: Some(error),
    }
}

/// The report of a run that selected `a` and `b`.
fn report(events: Vec<SessionEvent>) -> RunReport {
    let mut report = RunReport::new(folder());
    let selected = SessionEvent::RunSelected {
        flows: vec![FlowId::new("a"), FlowId::new("b")],
        skipped: Vec::new(),
    };
    for event in std::iter::once(selected).chain(events) {
        report.record(&entry(event));
    }
    report
}

fn not_found() -> CrampetError {
    CrampetError::new(Code::TargetNotFound, "Nothing matches home.greeting")
}

/// A flow's events: step s1 passes; then, unless the flow passed, s2 stops it.
fn flow(id: &str, status: RunResultStatus) -> Vec<SessionEvent> {
    let (s1, s2) = (StepPath::from_raw("s1"), StepPath::from_raw("s2"));
    let flow_id = FlowId::new(id);
    let mut events = vec![
        SessionEvent::RunFlowStarted {
            flow_id: flow_id.clone(),
        },
        SessionEvent::RunStepStarted {
            path: s1.clone(),
            flow_id: flow_id.clone(),
            intent: "Open the sign-in screen".to_owned(),
        },
        SessionEvent::RunStepResult {
            step: StepRecord {
                path: s1,
                flow_id: flow_id.clone(),
                status: StepStatus::Passed,
                duration_ms: 400,
                warnings: Vec::new(),
                error: None,
            },
        },
        SessionEvent::ArtifactCreated {
            path: format!("{id}/001-s1.snapshot.json"),
        },
    ];
    let passed = status.has_passed();
    if !passed {
        events.extend([
            SessionEvent::RunStepStarted {
                path: s2.clone(),
                flow_id: flow_id.clone(),
                intent: "Home greets the user".to_owned(),
            },
            SessionEvent::RunStepResult {
                step: StepRecord {
                    path: s2.clone(),
                    flow_id: flow_id.clone(),
                    status: StepStatus::Failed,
                    duration_ms: 10_000,
                    warnings: Vec::new(),
                    error: Some(not_found()),
                },
            },
            SessionEvent::ArtifactCreated {
                path: format!("{id}/divergence.png"),
            },
        ]);
    }
    events.push(SessionEvent::RunFlowFinished {
        result: FlowRecord {
            flow_id,
            status,
            duration_ms: 12_000,
            stopped_at: (!passed).then_some(s2),
            error: (!passed).then(not_found),
            app_state: Some(AppState::Foreground),
        },
    });
    events
}

fn concat(parts: Vec<Vec<SessionEvent>>) -> Vec<SessionEvent> {
    parts.into_iter().flatten().collect()
}

#[test]
fn the_exit_code_says_how_the_flows_ended() {
    use RunResultStatus::{Error, Failed, Passed};
    let completed = || vec![state(SessionState::Completed)];
    let driver_exited = CrampetError::new(Code::DriverUnavailable, "The driver exited");
    for (name, events, expected) in [
        (
            "every flow passed",
            concat(vec![flow("a", Passed), flow("b", Passed), completed()]),
            0,
        ),
        (
            "a flow failed",
            concat(vec![flow("a", Passed), flow("b", Failed), completed()]),
            1,
        ),
        // A failure is the app not being as a flow expects; an error later doesn't hide it.
        (
            "a failure wins over an error",
            concat(vec![
                flow("a", Failed),
                flow("b", Error),
                vec![errored(driver_exited)],
            ]),
            1,
        ),
        (
            "a flow couldn't go on",
            concat(vec![flow("a", Passed), flow("b", Error), completed()]),
            2,
        ),
        ("the stream ended early", flow("a", Passed), 2),
    ] {
        // Given the report of a run's events
        // When it's asked for the exit code
        let code = report(events).exit_code();

        // Then it says how the run ended
        assert_eq!(code, expected, "{name}");
    }
}

#[test]
fn a_session_error_exits_two_and_keeps_its_error() {
    // Given a build that failed
    let failed = CrampetError::new(Code::BuildFailed, "The build failed").with_hint("See the log");

    // When the run is reported
    let report = report(vec![state(SessionState::Building), errored(failed.clone())]);

    // Then it exits 2, keeping the error and what didn't run
    assert_eq!(report.exit_code(), 2);
    assert_eq!(report.error(), Some(&failed));
    let summary = report.summary();
    assert!(summary.contains("Stopped by an error"), "{summary}");
    assert!(summary.contains("Not run:\n  a\n  b"), "{summary}");
}

#[test]
fn a_cancelled_run_exits_130_even_after_a_failure() {
    // Given a failure, then a cancel
    let report = report(concat(vec![
        flow("a", RunResultStatus::Failed),
        vec![state(SessionState::Cancelled)],
    ]));

    // When / Then it exits 130 and says cancelled
    assert_eq!(report.exit_code(), 130);
    assert!(report.summary().contains("Cancelled"));
}

#[test]
fn a_flow_stopped_midway_is_reported_as_stopped_not_as_not_run() {
    // Given a cancel during the second flow's first step
    let report = report(concat(vec![
        flow("a", RunResultStatus::Passed),
        vec![
            SessionEvent::RunFlowStarted {
                flow_id: FlowId::new("b"),
            },
            SessionEvent::RunStepStarted {
                path: StepPath::from_raw("s1"),
                flow_id: FlowId::new("b"),
                intent: "Open the screen".to_owned(),
            },
            state(SessionState::Cancelled),
        ],
    ]));

    // When the summary is written
    let summary = report.summary();

    // Then it names the step and lists nothing as not run
    assert!(summary.contains(": 1 passed, 1 stopped"), "{summary}");
    assert!(summary.contains("- b stopped at s1: Open the screen, before it finished"));
    assert!(!summary.contains("Not run:"), "{summary}");
}

#[test]
fn only_warnings_and_errors_of_the_log_print() {
    // Given a new report
    let mut report = RunReport::new(folder());

    // When it records an info, a debug and a warning line
    let lines: Vec<String> = [
        (LogLevel::Info, "Skipped `b`: it runs only in `staging`"),
        (LogLevel::Debug, "noise"),
        (LogLevel::Warning, "slow simulator"),
    ]
    .into_iter()
    .flat_map(|(level, message)| {
        report.record(&entry(SessionEvent::Log {
            level,
            message: message.to_owned(),
        }))
    })
    .collect();

    // Then only the warning prints
    assert_eq!(lines, vec!["warning: slow simulator".to_owned()]);
}

#[test]
fn the_selection_prints_nothing_and_the_summary_names_what_didnt_run() {
    // Given one flow selected and one skipped
    let mut report = RunReport::new(folder());
    let skipped = SkippedFlow {
        flow_id: FlowId::new("b"),
        restricted_by: FlowId::new("b"),
        environments: vec!["qa".to_owned()],
    };

    // When the selection is recorded and the session errors
    let lines = report.record(&entry(SessionEvent::RunSelected {
        flows: vec![FlowId::new("a")],
        skipped: vec![skipped],
    }));

    // Then nothing printed then, but the summary lists both
    assert_eq!(lines, Vec::<String>::new());
    report.record(&entry(state(SessionState::Error)));
    let summary = report.summary();
    assert!(summary.contains(": 1 skipped, 1 not run"), "{summary}");
    assert!(
        summary.contains("Skipped:\n  b: it runs only in `qa`\n\nNot run:\n  a\n"),
        "{summary}"
    );
}

struct Entries(VecDeque<Result<SessionEntry, CrampetError>>);

impl EntrySource for Entries {
    fn next_entry(
        &mut self,
    ) -> impl Future<Output = Option<Result<SessionEntry, CrampetError>>> + Send {
        std::future::ready(self.0.pop_front())
    }
}

/// A log that can't be read ends the stream early: the report keeps what it saw, and a failed
/// flow still exits 1.
#[tokio::test]
async fn following_a_stream_that_fails_keeps_the_report() {
    // Given a failed flow, then a log that can't be read
    let mut entries: VecDeque<_> = flow("a", RunResultStatus::Failed)
        .into_iter()
        .map(|event| Ok(entry(event)))
        .collect();
    entries.push_back(Err(CrampetError::new(Code::StorageFailed, "Disk full")));

    // When the report follows it
    let (report, failure) = RunReport::new(folder()).following(Entries(entries)).await;

    // Then the report keeps the flow and still exits 1
    assert_eq!(
        failure.map(|failure| failure.code),
        Some(Code::StorageFailed)
    );
    let flows: Vec<FlowId> = report.results().into_iter().map(|r| r.flow_id).collect();
    assert_eq!(flows, vec![FlowId::new("a")]);
    assert_eq!(report.exit_code(), 1);
    assert!(report.summary().contains("✗ a failed at s2"));
}

#[test]
fn a_clock_that_steps_back_shows_no_negative_duration() {
    // Given a new report
    let mut report = RunReport::new(folder());

    // When the end is stamped before the start
    report.record(&SessionEntry {
        seq: 1,
        at: reference(10),
        event: state(SessionState::Queued),
    });
    report.record(&SessionEntry {
        seq: 2,
        at: reference(9),
        event: state(SessionState::Error),
    });

    // Then the duration is zero
    let summary = report.summary();
    assert!(
        summary.contains("Stopped by an error in 0.0 s"),
        "{summary}"
    );
}

#[test]
fn steps_print_their_intent_status_and_error() {
    // Given a new report
    let mut report = RunReport::new(folder());

    // When it records a failed flow
    let lines: Vec<String> = flow("a", RunResultStatus::Failed)
        .into_iter()
        .flat_map(|event| report.record(&entry(event)))
        .collect();

    // Then each step and the flow print
    assert_eq!(
        lines,
        vec![
            "",
            "a",
            "  ✓ s1  Open the sign-in screen (0.4 s)",
            "  ✗ s2  Home greets the user (10.0 s)",
            "      TARGET_NOT_FOUND: Nothing matches home.greeting",
            "✗ a failed at s2 in 12.0 s",
        ]
    );
}

#[test]
fn durations_read_the_same_in_every_locale() {
    // Given durations and how they read
    for (milliseconds, shown) in [
        (0, "0.0 s"),
        (449, "0.4 s"),
        (59_960, "1 min 0.0 s"),
        (83_400, "1 min 23.4 s"),
    ] {
        // When a flow of that length finishes
        let mut report = RunReport::new(folder());
        let lines = report.record(&entry(SessionEvent::RunFlowFinished {
            result: FlowRecord {
                flow_id: FlowId::new("a"),
                status: RunResultStatus::Passed,
                duration_ms: milliseconds,
                stopped_at: None,
                error: None,
                app_state: None,
            },
        }));

        // Then it prints that way
        assert_eq!(lines, vec![format!("✓ a passed in {shown}")]);
    }
}

#[test]
fn the_summary_names_the_divergence_evidence() {
    // When a completed run with a failed flow is reported
    let report = report(concat(vec![
        flow("a", RunResultStatus::Failed),
        vec![state(SessionState::Completed)],
    ]));

    // Then the summary names the step, the error and the evidence
    let summary = report.summary();
    assert!(summary.contains("Completed in "), "{summary}");
    assert!(summary.contains(": 1 failed"), "{summary}");
    assert!(
        summary.contains("✗ a failed at s2: Home greets the user"),
        "{summary}"
    );
    assert!(
        summary.contains("  TARGET_NOT_FOUND: Nothing matches home.greeting"),
        "{summary}"
    );
    assert!(
        summary.contains(&format!("  evidence  {}\n", evidence("a/divergence.png"))),
        "{summary}"
    );
    assert!(
        summary.contains(&format!("            {}\n", evidence_folder("a"))),
        "{summary}"
    );
    assert!(
        !summary.contains("001-s1"),
        "every step's snapshot is in the flow's folder"
    );
    assert!(
        summary.ends_with(&format!("Session: {}", session())),
        "{summary}"
    );
}

/// `--junit` reads the same fold as the summary: the flows, with the summary's evidence.
#[test]
fn the_junit_report_has_the_summarys_flows_and_evidence() {
    // When a failed then cancelled run is written as JUnit
    let xml = report(concat(vec![
        flow("a", RunResultStatus::Failed),
        vec![state(SessionState::Cancelled)],
    ]))
    .junit()
    .xml();

    // Then it holds the failed case, its evidence and the skipped one
    assert!(
        xml.contains(r#"<testcase name="a" classname="crampet" time="12.000">"#),
        "{xml}"
    );
    assert!(xml.contains(&evidence("a/divergence.png")), "{xml}");
    assert!(
        xml.contains(r#"<skipped message="not run: the run was cancelled"/>"#),
        "{xml}"
    );
}

#[test]
fn a_flaky_flow_is_shown_with_what_failed_and_the_run_passes() {
    // Given a run where one flow passed on its second attempt
    let report = report(concat(vec![
        flow("a", RunResultStatus::Failed),
        flow("a", RunResultStatus::Flaky),
        flow("b", RunResultStatus::Passed),
        vec![state(SessionState::Completed)],
    ]));

    // When it's summed up
    let summary = report.summary();

    // Then it shows the flaky flow with its failure, and the run passes
    assert!(summary.contains("1 passed, 1 flaky"), "{summary}");
    assert!(
        summary.contains("! a flaky: passed on attempt 2\n✗ a failed at s2: Home greets the user"),
        "{summary}"
    );
    assert_eq!(report.exit_code(), 0);
}
