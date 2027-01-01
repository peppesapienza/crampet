use crate::support;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crampet_device::{AppState, CrashReport, ElementNode, ElementRef, Snapshot};
use crampet_execution::{
    Divergence, EvidenceContents, EvidenceFile, RunResult, RunResultStatus, StepPath, StepResult,
    StepStatus,
};
use crampet_flows::StepId;
use crampet_persistence::{SessionFolder, SessionStore};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, ProjectId, Rect, Role, SessionId, Size};
use support::{TemporaryFolder, expect_code, file_paths, since_reference};

fn project() -> ProjectId {
    ProjectId::new("6F1C2B0E-4D7A-4B8E-9C3D-2A5F7E8B1D40")
}

fn session() -> SessionId {
    SessionId::parse("0B9E4C1A-7F2D-4E3B-8A6C-5D1F9E2B7A30").unwrap()
}

fn folder_in(location: &Path) -> SessionFolder {
    SessionStore::new(location).folder(&session(), &project())
}

#[test]
fn a_session_is_kept_by_project_or_directly_in_an_artifacts_directory() {
    // Given a store, and one redirected to an artifacts directory
    let cases = [
        (
            SessionStore::new("/support/Crampet"),
            Path::new("/support/Crampet/projects")
                .join(project().as_str())
                .join("sessions")
                .join(session().to_string()),
        ),
        (
            SessionStore::redirected_to("/ci/out"),
            Path::new("/ci/out").join(session().to_string()),
        ),
    ];
    for (store, expected) in cases {
        // When a session's folder is asked for
        let folder = store.folder(&session(), &project());

        // Then it's there, with its log and artifacts
        assert_eq!(folder.path, expected);
        assert_eq!(folder.events(), expected.join("events.ndjson"));
        assert_eq!(folder.artifacts(), expected.join("artifacts"));
    }
}

/// The fixture's flow, failing its last step with every step's screenshot taken and the app
/// crashed: every kind of evidence, named and laid out by D30.
#[test]
fn a_runs_evidence_is_written_in_the_d30_layout() {
    // Given a failed run with a screenshot of each step and a crash
    let location = TemporaryFolder::new();
    let crash = location.join("SampleApp-2026-10-14-091203.ips");
    fs::write(&crash, br#"{"bug_type":"309"}"#).unwrap();
    let result = fixture_run(&crash);
    let folder = folder_in(location.path());

    // When its evidence is written
    folder.write_evidence(&result.evidence_files(1)).unwrap();

    // Then every file is where D30 puts it
    let flow = "auth.sign-in-open-settings";
    let mut expected: Vec<String> = (1..=6)
        .flat_map(|n| {
            [
                format!("{flow}/00{n}-s{n}.png"),
                format!("{flow}/00{n}-s{n}.snapshot.json"),
            ]
        })
        .chain([
            format!("{flow}/crash.ips"),
            format!("{flow}/divergence.png"),
            format!("{flow}/divergence.snapshot.json"),
        ])
        .collect();
    expected.sort();
    assert_eq!(file_paths(&folder.artifacts()), expected);

    // And holds what was captured
    let s3 = folder.artifacts().join(flow).join("003-s3.snapshot.json");
    assert_eq!(
        Some(SessionFolder::snapshot(&s3).unwrap()),
        result.steps[2].snapshot
    );
    assert_eq!(
        fs::read(folder.artifacts().join(flow).join("divergence.png")).unwrap(),
        png("s6")
    );
    assert_eq!(
        fs::read(folder.artifacts().join(flow).join("crash.ips")).unwrap(),
        fs::read(&crash).unwrap()
    );
}

#[test]
fn the_artifacts_are_listed_with_their_sizes() {
    // Given a session with no artifacts
    let location = TemporaryFolder::new();
    let crash = location.join("a.ips");
    fs::write(&crash, b"{}").unwrap();
    let folder = folder_in(location.path());
    assert_eq!(folder.artifact_files().unwrap(), []);

    // When a run's evidence and a log are written
    folder
        .write_evidence(&fixture_run(&crash).evidence_files(1))
        .unwrap();
    fs::write(folder.artifacts().join("driver.log"), b"log").unwrap();

    // Then each file is listed, with its size
    let files = folder.artifact_files().unwrap();
    let paths: Vec<String> = files.iter().map(|file| file.path.clone()).collect();
    assert_eq!(paths, file_paths(&folder.artifacts()));
    let log = files.iter().find(|file| file.path == "driver.log");
    assert_eq!(log.map(|file| file.bytes), Some(3));
}

/// Unix only: Windows has no mode bits that keep a folder's owner from listing it.
#[cfg(unix)]
#[test]
fn a_folder_of_evidence_that_doesnt_read_is_an_error() {
    use std::os::unix::fs::PermissionsExt;

    // Given a folder of evidence with no permissions
    let location = TemporaryFolder::new();
    let folder = folder_in(location.path());
    let locked = folder.artifacts().join("auth.login");
    fs::create_dir_all(&locked).unwrap();
    fs::write(locked.join("001-s1.snapshot.json"), b"{}").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    // Root reads anything.
    let readable = fs::read_dir(&locked).is_ok();

    // When the artifacts are listed
    let result = folder.artifact_files();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    // Then it's an error, not a shorter list
    if !readable {
        expect_code(Code::StorageFailed, result);
    }
}

#[test]
fn writing_again_replaces_the_evidence() {
    // Given evidence already written
    let location = TemporaryFolder::new();
    let crash = location.join("a.ips");
    fs::write(&crash, b"first").unwrap();
    let folder = folder_in(location.path());
    folder
        .write_evidence(&fixture_run(&crash).evidence_files(1))
        .unwrap();

    // When written again with a new crash report
    fs::write(&crash, b"second").unwrap();
    folder
        .write_evidence(&fixture_run(&crash).evidence_files(1))
        .unwrap();

    // Then the new one is there
    let copied = folder
        .artifacts()
        .join("auth.sign-in-open-settings/crash.ips");
    assert_eq!(fs::read_to_string(copied).unwrap(), "second");
}

#[test]
fn a_path_outside_the_artifacts_is_refused() {
    // Given paths that escape or aren't plain
    for path in ["../escape.png", "/abs.png", "a//b.png", "a/./b.png", ""] {
        let location = TemporaryFolder::new();
        let folder = folder_in(location.path());

        // When / Then it's refused, and nothing is written
        expect_code(
            Code::InvalidArguments,
            folder.write_evidence(&[EvidenceFile {
                path: path.to_owned(),
                contents: EvidenceContents::Png(Vec::new()),
            }]),
        );
        assert_eq!(file_paths(location.path()), Vec::<String>::new(), "{path}");
    }
}

fn fixture_run(crash: &Path) -> RunResult {
    let flow = FlowId::new("auth.sign-in-open-settings");
    let error = CrampetError::new(Code::AppNotRunning, "The app isn't running");
    let steps = (1..=6)
        .map(|number| StepResult {
            path: StepPath::new(vec![StepId::from(format!("s{number}").as_str())]),
            flow_id: flow.clone(),
            status: if number == 6 {
                StepStatus::Failed
            } else {
                StepStatus::Passed
            },
            duration: Duration::from_millis(300),
            warnings: Vec::new(),
            error: (number == 6).then(|| error.clone()),
            snapshot: Some(screen(&format!("s{number}"))),
            screenshot: Some(png(&format!("s{number}"))),
        })
        .collect();
    RunResult {
        flow_id: flow.clone(),
        status: RunResultStatus::Failed,
        duration: Duration::from_secs(4),
        steps,
        divergence: Some(Divergence {
            path: StepPath::from_raw("s6"),
            flow_id: flow,
            intent: "Settings is shown for the signed-in user".to_owned(),
            error,
            snapshot: Some(screen("s6")),
            screenshot: Some(png("s6")),
            app_state: Some(AppState::NotRunning),
            crash: Some(CrashReport {
                file: PathBuf::from(crash),
                app_id: "dev.crampet.SampleApp".to_owned(),
                date: since_reference(813_661_923.0),
                exception: Some("EXC_BREAKPOINT".to_owned()),
                reason: Some("Trace/BPT trap: 5".to_owned()),
                frames: Vec::new(),
            }),
        }),
    }
}

/// A one-element screen named `name`.
fn screen(name: &str) -> Snapshot {
    let mut text = ElementNode::new(
        ElementRef::new(2),
        Role::StaticText,
        "StaticText",
        Rect::new(20.0, 100.0, 200.0, 22.0),
    );
    text.identifier = Some(name.to_owned());
    text.label = Some(format!("Screen {name}"));
    let mut root = ElementNode::new(
        ElementRef::new(1),
        Role::Application,
        "Application",
        Rect::new(0.0, 0.0, 402.0, 874.0),
    );
    root.children = vec![text];
    Snapshot {
        generation: 1,
        app_id: "dev.crampet.SampleApp".to_owned(),
        root,
        system: Vec::new(),
        screen: Size::new(402.0, 874.0),
        taken_at: since_reference(813_661_920.0),
    }
}

/// Stand-in bytes for the screenshot of `name`.
fn png(name: &str) -> Vec<u8> {
    format!("PNG {name}").into_bytes()
}
