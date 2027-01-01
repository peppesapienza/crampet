//! The `JUnit` report. There's no XML parser among the workspace's dependencies, so the
//! report is checked as text.

use std::fs;
use std::time::{Duration, SystemTime};

use crampet_device::{AppState, DeviceLocale, OsVersion};
use crampet_engine::progress::RunProgress;
use crampet_engine::session_event::{FlowRecord, SkippedFlow, StepRecord};
use crampet_engine::session_event::{SessionEntry, SessionEvent, SessionState};
use crampet_engine::{JunitReport, SessionFiles};

use crampet_execution::{HealMode, RunResultStatus, RunSetup, StepPath, StepStatus, Trigger};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Platform, ProjectId, RunId};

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

fn id(raw: &str) -> FlowId {
    FlowId::new(raw)
}

fn s1() -> StepPath {
    StepPath::from_raw("s1")
}

fn s2() -> StepPath {
    StepPath::from_raw("s2")
}

fn not_found() -> CrampetError {
    CrampetError::new(Code::TargetNotFound, "Nothing matches home.greeting")
        .with_hint("Check the screen")
}

fn state(state: SessionState) -> SessionEvent {
    SessionEvent::state_changed(state)
}

fn errored(state: SessionState, error: CrampetError) -> SessionEvent {
    SessionEvent::StateChanged {
        state,
        error: Some(error),
    }
}

fn setup() -> SessionEvent {
    SessionEvent::RunStarted {
        run_id: RunId::new(),
        project_id: ProjectId::new("p1"),
        setup: RunSetup {
            platform: Platform::Ios,
            device_name: "iPhone 17".to_owned(),
            os_name: "iOS".to_owned(),
            os_version: OsVersion::new(vec![27, 0]),
            locale: DeviceLocale::new("en_US").unwrap(),
            services_off: std::collections::BTreeSet::new(),
            build: Some("abc123".to_owned()),
            revision: None,
            trigger: Trigger::Ci,
            environment: None,
            heal_mode: HealMode::Off,
        },
        flows: vec![],
    }
}

/// 2001-01-01, the report's expected timestamp.
fn reference_date() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_hours(271_752)
}

fn progress(events: Vec<SessionEvent>) -> RunProgress {
    let mut progress = RunProgress::new();
    for (index, event) in events.into_iter().enumerate() {
        progress.apply(&SessionEntry {
            seq: index as u64 + 1,
            at: reference_date(),
            event,
        });
    }
    progress
}

/// The report of a run that selected `flows` and skipped `skipped`, then logged `events`.
fn xml(events: Vec<SessionEvent>, flows: &[&str], skipped: Vec<SkippedFlow>) -> String {
    let mut all = vec![SessionEvent::RunSelected {
        flows: flows.iter().map(|flow| id(flow)).collect(),
        skipped,
    }];
    all.extend(events);
    JunitReport::with_hostname(progress(all), folder(), "ci-mac".to_owned()).xml()
}

/// A flow's events: step s1 passes; then, unless the flow passed, s2 stops it.
fn flow(flow: &str, status: RunResultStatus) -> Vec<SessionEvent> {
    let passed = status.has_passed();
    let mut events = vec![
        SessionEvent::RunFlowStarted { flow_id: id(flow) },
        SessionEvent::RunStepStarted {
            path: s1(),
            flow_id: id(flow),
            intent: "Open the sign-in screen".to_owned(),
        },
        SessionEvent::RunStepResult {
            step: StepRecord {
                path: s1(),
                flow_id: id(flow),
                status: StepStatus::Passed,
                duration_ms: 400,
                warnings: vec![],
                error: None,
            },
        },
        SessionEvent::ArtifactCreated {
            path: format!("{flow}/001-s1.snapshot.json"),
        },
    ];
    if !passed {
        events.extend([
            SessionEvent::RunStepStarted {
                path: s2(),
                flow_id: id(flow),
                intent: "Home greets the user".to_owned(),
            },
            SessionEvent::RunStepResult {
                step: StepRecord {
                    path: s2(),
                    flow_id: id(flow),
                    status: StepStatus::Failed,
                    duration_ms: 10_000,
                    warnings: vec![],
                    error: Some(not_found()),
                },
            },
            SessionEvent::ArtifactCreated {
                path: format!("{flow}/divergence.png"),
            },
        ]);
    }
    events.push(SessionEvent::RunFlowFinished {
        result: FlowRecord {
            flow_id: id(flow),
            status,
            duration_ms: 12_000,
            stopped_at: (!passed).then(s2),
            error: (!passed).then(not_found),
            app_state: Some(AppState::Foreground),
        },
    });
    events
}

fn skipped_d() -> SkippedFlow {
    SkippedFlow {
        flow_id: id("d"),
        restricted_by: id("d"),
        environments: vec!["qa".to_owned()],
    }
}

#[test]
fn one_testcase_per_flow_with_the_counts() {
    // Given a run with a pass, a failure, an error and a skipped flow
    let mut events = vec![state(SessionState::Executing), setup()];
    events.extend(flow("a", RunResultStatus::Passed));
    events.extend(flow("b", RunResultStatus::Failed));
    events.extend(flow("c", RunResultStatus::Error));
    events.push(state(SessionState::Completed));

    // When the report is written
    let xml = xml(events, &["a", "b", "c"], vec![skipped_d()]);

    // Then it counts and lists every flow
    let lines: Vec<&str> = xml.lines().collect();

    assert_eq!(lines[0], r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    assert_eq!(lines[1], "<testsuites>");
    assert_eq!(
        lines[2],
        r#"  <testsuite name="crampet" tests="4" failures="1" errors="1" skipped="1" time="0.000" timestamp="2001-01-01T00:00:00" hostname="ci-mac" id="0" package="crampet">"#
    );
    assert_eq!(xml.matches("<system-out/>").count(), 1);
    assert_eq!(xml.matches("<system-err").count(), 1);
    let names: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.strip_prefix(r#"    <testcase name=""#))
        .map(|rest| rest.split('"').next().unwrap())
        .collect();
    assert_eq!(names, ["a", "b", "c", "d"]);
    assert!(xml.contains(r#"<testcase name="a" classname="crampet" time="12.000"/>"#));
    assert!(xml.contains(r#"<testcase name="b" classname="crampet" time="12.000">"#));
    assert!(xml.contains("      <failure "));
    assert!(xml.contains("      <error "));
    assert!(xml.contains(r#"<skipped message="it runs only in `qa`"/>"#));
    assert!(xml.contains(r#"<property name="device" value="iPhone 17"/>"#));
    assert!(xml.contains(r#"<property name="os" value="iOS 27.0"/>"#));
    assert!(xml.contains(&format!(
        r#"<property name="session" value="{}"/>"#,
        session()
    )));
}

#[test]
fn a_failure_carries_the_step_the_code_and_the_evidence() {
    // Given a failed flow
    let mut events = flow("a", RunResultStatus::Failed);
    events.push(state(SessionState::Completed));

    // When the report is written
    let xml = xml(events, &["a"], vec![]);

    // Then the failure names the step and its evidence
    assert!(
        xml.contains(&format!(
            "{}{}{}{}{}  {}\n  {}</failure>",
            r#"<failure message="at s2: Nothing matches home.greeting" type="TARGET_NOT_FOUND">"#,
            "s2: Home greets the user\n",
            "TARGET_NOT_FOUND: Nothing matches home.greeting\n",
            "hint: Check the screen\n",
            "evidence:\n",
            evidence("a/divergence.png"),
            evidence_folder("a"),
        )),
        "{xml}"
    );
}

/// A build that fails runs no flow: CI must see errors, not an empty green report.
#[test]
fn flows_a_failed_session_didnt_get_to_are_errors() {
    // Given a run whose build failed
    let failed = CrampetError::new(Code::BuildFailed, "The build failed");
    let events = vec![
        state(SessionState::Building),
        errored(SessionState::Error, failed),
    ];

    // When the report is written
    let xml = xml(events, &["a"], vec![]);

    // Then the flow is an error with the build's code
    assert!(xml.contains(
        r#"<error message="not run: The build failed" type="BUILD_FAILED">BUILD_FAILED: The build failed</error>"#
    ));
    assert!(xml.contains("<system-err>BUILD_FAILED: The build failed</system-err>"));
}

#[test]
fn a_cancelled_run_errors_the_flow_under_way_and_skips_the_rest() {
    // Given a run cancelled during its second flow
    let mut events = flow("a", RunResultStatus::Passed);
    events.extend([
        SessionEvent::RunFlowStarted { flow_id: id("b") },
        SessionEvent::RunStepStarted {
            path: s1(),
            flow_id: id("b"),
            intent: "Open the screen".to_owned(),
        },
        state(SessionState::Cancelled),
    ]);

    // When the report is written
    let xml = xml(events, &["a", "b", "c"], vec![]);

    // Then `b` is an error and `c` is skipped
    assert!(xml.contains(
        r#"<error message="stopped at s1 before it finished" type="cancelled">s1: Open the screen</error>"#
    ));
    assert!(xml.contains(concat!(
        r#"<testcase name="c" classname="crampet">"#,
        "\n",
        r#"      <skipped message="not run: the run was cancelled"/>"#
    )));
}

/// The strict Ant/Jenkins `JUnit` XSD, which a real run's report was validated against: no
/// attributes on `testsuites`, and a suite of properties, testcases, `system-out`, `system-err`.
#[test]
fn every_run_matches_the_strict_schemas_shape() {
    // Given a completed, a failed-to-build and a cancelled run
    let mut completed = flow("a", RunResultStatus::Passed);
    completed.extend(flow("b", RunResultStatus::Failed));
    completed.extend(flow("c", RunResultStatus::Error));
    completed.push(state(SessionState::Completed));
    let mut cancelled = flow("a", RunResultStatus::Passed);
    cancelled.push(state(SessionState::Cancelled));
    let runs = [
        completed,
        vec![errored(
            SessionState::Error,
            CrampetError::new(Code::BuildFailed, "No build"),
        )],
        cancelled,
    ];
    for events in runs {
        let mut all = vec![setup()];
        all.extend(events);

        // When the report is written
        let xml = xml(all, &["a", "b", "c"], vec![skipped_d()]);

        // Then the suite has the schema's attributes and children
        let lines: Vec<&str> = xml.lines().collect();
        assert_eq!(lines[1], "<testsuites>");
        for name in [
            "name", "tests", "failures", "errors", "time", "hostname", "id", "package",
        ] {
            assert!(lines[2].contains(&format!(" {name}=\"")), "{name}");
        }
        // The suite's children are the lines indented by four that open an element.
        let children: Vec<&str> = lines
            .iter()
            .filter_map(|line| line.strip_prefix("    <"))
            .filter(|rest| !rest.starts_with('/'))
            .map(|rest| rest.split([' ', '>', '/']).next().unwrap())
            .collect();
        let mut expected = vec!["properties"];
        expected.extend(["testcase"; 4]);
        expected.extend(["system-out", "system-err"]);
        assert_eq!(children, expected, "{xml}");
    }
}

#[test]
fn text_and_attributes_are_escaped() {
    // Given markup and control characters in an error, an intent and a flow id
    let nasty = CrampetError::new(
        Code::AssertionFailed,
        "Expected \"<Hello & 'welcome'>\"\nbut saw ]]> \u{1B}[31mred\u{7}",
    );
    let odd_id = vec![SessionEvent::RunSelected {
        flows: vec![id("a&b")],
        skipped: vec![],
    }];

    // When both reports are written
    let odd = JunitReport::new(progress(odd_id), folder()).xml();
    let xml = xml(
        vec![
            SessionEvent::RunFlowStarted { flow_id: id("a") },
            SessionEvent::RunStepStarted {
                path: s1(),
                flow_id: id("a"),
                intent: "Greets <you> & \"me\"".to_owned(),
            },
            SessionEvent::RunFlowFinished {
                result: FlowRecord {
                    flow_id: id("a"),
                    status: RunResultStatus::Failed,
                    duration_ms: 5,
                    stopped_at: Some(s1()),
                    error: Some(nasty),
                    app_state: None,
                },
            },
            state(SessionState::Completed),
        ],
        &["a"],
        vec![],
    );

    // Then everything is escaped
    assert!(
        xml.contains(
            "<failure message=\"at s1: Expected &quot;&lt;Hello &amp; &apos;welcome&apos;&gt;&quot;&#10;but saw ]]&gt; \u{FFFD}[31mred\u{FFFD}\""
        ),
        "{xml}"
    );
    assert!(
        xml.contains(">s1: Greets &lt;you&gt; &amp; \"me\"\n"),
        "{xml}"
    );
    assert!(odd.contains(r#"<testcase name="a&amp;b" classname="crampet">"#));
}

#[test]
fn writing_the_report_creates_its_folder() {
    // Given a path in a folder that isn't there
    let folder = std::env::temp_dir().join(format!("junit-{}", uuid::Uuid::new_v4()));
    let file = folder.join("reports/crampet.xml");
    let report = JunitReport::new(progress(flow("a", RunResultStatus::Passed)), self::folder());

    // When the report is written
    report.write(&file).unwrap();

    // Then the file holds it
    assert_eq!(fs::read_to_string(&file).unwrap(), report.xml());
    fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_flaky_flow_passes_and_keeps_its_failed_attempts() {
    let mut events = flow("a", RunResultStatus::Failed);
    events.extend(flow("a", RunResultStatus::Flaky));
    events.push(state(SessionState::Completed));
    let xml = xml(events, &["a"], vec![]);

    assert!(
        xml.contains(r#"tests="1" failures="0" errors="0" skipped="0""#),
        "{xml}"
    );
    assert!(
        xml.contains(&format!(
            "{}\n      {}{}",
            r#"<testcase name="a" classname="crampet" time="12.000">"#,
            r#"<flakyFailure message="at s2: Nothing matches home.greeting" type="TARGET_NOT_FOUND">"#,
            "s2: Home greets the user",
        )),
        "{xml}"
    );
    assert!(xml.contains("</flakyFailure>\n    </testcase>"), "{xml}");
}
