//! The Evidence tab's model on a run whose second flow failed where
//! an alert's button was renamed.

use crate::support;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crampet_device::{DeviceLocale, ElementNode, ElementRef, OsVersion, Snapshot};
use crampet_engine::session_event::SessionEvent;
use crampet_engine::session_event::{FlowRecord, FlowText, StepRecord};
use crampet_engine::{EvidenceFile, LastGreenEvidence};

use crampet_execution::{HealMode, RunResultStatus, RunSetup, StepPath, StepStatus, Trigger};
use crampet_primitives::error::Code;
use crampet_primitives::{
    CrampetError, FlowId, Platform, ProjectId, Rect, Role, RunId, SessionId, Size,
};
use crampet_workspace::evidence::{
    EvidenceItemKind, EvidenceModel, Mark, Preview, PreviewEvidence, SnapshotPreview,
};
use crampet_workspace::runs::RunViewState;

const DELETE_CARD_YAML: &str = r#"crampet: 0
id: pay.delete-card
name: Delete a single-use card
intent: Delete the card
steps:
  - id: s1
    intent: Sign in
    runFlow: { ref: auth.sign-in }
  - id: s2
    intent: Open the card
    tapOn:
      selector: { id: "pay.card" }
  - id: s3
    intent: Confirm deleting the card
    tapOn:
      selector: { role: button, label: "Delete" }
"#;

const SIGN_IN_YAML: &str = r#"crampet: 0
id: auth.sign-in
name: Sign in
intent: Sign in
steps:
  - id: s1
    intent: Continue
    tapOn:
      selector: { role: button, label: "Continue" }
"#;

const PATHS: [(&str, u64); 6] = [
    ("auth.sign-in/001-s1.snapshot.json", 40_000),
    ("driver.log", 412_000),
    ("pay.delete-card/001-s1~s1.snapshot.json", 41_000),
    ("pay.delete-card/002-s2.snapshot.json", 42_000),
    ("pay.delete-card/divergence.png", 127_000),
    ("pay.delete-card/divergence.snapshot.json", 50_000),
];

fn card() -> FlowId {
    FlowId::new("pay.delete-card")
}

fn sign_in() -> FlowId {
    FlowId::new("auth.sign-in")
}

fn folder() -> PathBuf {
    PathBuf::from("/sessions/7CD4")
}

fn failure() -> CrampetError {
    CrampetError::new(Code::TargetNotFound, "No button \"Delete\"")
}

fn step(path: &str, flow: FlowId, status: StepStatus) -> SessionEvent {
    SessionEvent::RunStepResult {
        step: StepRecord {
            path: StepPath::from_raw(path),
            flow_id: flow,
            status,
            duration_ms: 10,
            warnings: Vec::new(),
            error: (status == StepStatus::Failed).then(failure),
        },
    }
}

fn started(path: &str, flow: FlowId, intent: &str) -> SessionEvent {
    SessionEvent::RunStepStarted {
        path: StepPath::from_raw(path),
        flow_id: flow,
        intent: intent.to_owned(),
    }
}

fn finished(flow: FlowId, status: RunResultStatus, stopped_at: Option<&str>) -> SessionEvent {
    SessionEvent::RunFlowFinished {
        result: FlowRecord {
            flow_id: flow,
            status,
            duration_ms: 100,
            stopped_at: stopped_at.map(StepPath::from_raw),
            error: stopped_at.map(|_| failure()),
            app_state: None,
        },
    }
}

/// The run through its first `count` events; all when `None`.
fn run(count: Option<usize>) -> RunViewState {
    let events = vec![
        SessionEvent::RunStarted {
            run_id: RunId::new(),
            project_id: ProjectId::new(support::PROJECT_ID),
            setup: RunSetup {
                platform: Platform::Ios,
                device_name: "iPhone 17".to_owned(),
                os_name: "iOS".to_owned(),
                os_version: OsVersion::new(vec![27, 0]),
                locale: DeviceLocale::new("en_US").unwrap(),
                services_off: std::collections::BTreeSet::new(),
                build: None,
                revision: None,
                trigger: Trigger::App,
                environment: None,
                heal_mode: HealMode::Off,
            },
            flows: vec![
                FlowText {
                    id: sign_in(),
                    text: SIGN_IN_YAML.to_owned(),
                },
                FlowText {
                    id: card(),
                    text: DELETE_CARD_YAML.to_owned(),
                },
            ],
        },
        SessionEvent::ArtifactCreated {
            path: "driver.log".to_owned(),
        },
        SessionEvent::RunFlowStarted { flow_id: sign_in() },
        started("s1", sign_in(), "Continue"),
        step("s1", sign_in(), StepStatus::Passed),
        finished(sign_in(), RunResultStatus::Passed, None),
        SessionEvent::RunFlowStarted { flow_id: card() },
        started("s1", card(), "Sign in"),
        started("s1/s1", sign_in(), "Continue"),
        step("s1/s1", sign_in(), StepStatus::Passed),
        step("s1", card(), StepStatus::Passed),
        started("s2", card(), "Open the card"),
        step("s2", card(), StepStatus::Passed),
        started("s3", card(), "Confirm deleting the card"),
        step("s3", card(), StepStatus::Failed),
        finished(card(), RunResultStatus::Failed, Some("s3")),
    ];
    let count = count.unwrap_or(events.len());
    let mut state = RunViewState::default();
    for (offset, event) in events.into_iter().take(count).enumerate() {
        state.apply(&support::entry(
            offset as u64 + 1,
            support::date(100.0),
            event,
        ));
    }
    state
}

fn node(number: usize, role: Role, frame: Rect) -> ElementNode {
    ElementNode::new(ElementRef::new(number), role, role_name(role), frame)
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Application => "application",
        Role::Alert => "alert",
        Role::Keyboard => "keyboard",
        _ => "button",
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn snapshot(elements: Vec<ElementNode>, system: Vec<ElementNode>) -> Snapshot {
    let mut root = node(0, Role::Application, rect(0.0, 0.0, 402.0, 874.0));
    root.children = elements;
    Snapshot {
        generation: 1,
        app_id: "app".to_owned(),
        root,
        system,
        screen: Size {
            width: 402.0,
            height: 874.0,
        },
        taken_at: SystemTime::now(),
    }
}

fn button(number: usize, label: &str, y: f64) -> ElementNode {
    let mut button = node(number, Role::Button, rect(20.0, y, 160.0, 44.0));
    button.label = Some(label.to_owned());
    button
}

fn alert(confirm: &str) -> ElementNode {
    let mut alert = node(10, Role::Alert, rect(60.0, 320.0, 280.0, 200.0));
    alert.label = Some("Delete card?".to_owned());
    alert.children = vec![button(11, "Cancel", 470.0), button(12, confirm, 470.0)];
    alert
}

fn green() -> LastGreenEvidence {
    LastGreenEvidence {
        run: RunId::new(),
        session: SessionId::new(),
        finished_at: support::date(50.0),
        snapshot: EvidenceFile {
            path: "pay.delete-card/003-s3.snapshot.json".to_owned(),
            bytes: 50_000,
            file: PathBuf::from("/sessions/green/artifacts/pay.delete-card/003-s3.snapshot.json"),
        },
    }
}

fn divergence() -> (String, Snapshot) {
    (
        "pay.delete-card/divergence.snapshot.json".to_owned(),
        snapshot(Vec::new(), vec![alert("Delete card")]),
    )
}

fn reader(green: &LastGreenEvidence) -> PreviewEvidence {
    let mut card = button(3, "Card", 200.0);
    card.identifier = Some("pay.card".to_owned());
    card.frame = rect(20.0, 200.0, 360.0, 120.0);
    PreviewEvidence::new(
        &folder(),
        &PATHS,
        HashMap::from([
            divergence(),
            (
                "pay.delete-card/002-s2.snapshot.json".to_owned(),
                snapshot(vec![card], Vec::new()),
            ),
            // The app's own alert, which a tap finds, unlike a system one.
            (
                "pay.delete-card/003-s3.snapshot.json".to_owned(),
                snapshot(vec![alert("Delete")], Vec::new()),
            ),
        ]),
        Some(green.clone()),
    )
}

async fn loaded(green: &LastGreenEvidence) -> (EvidenceModel, RunViewState) {
    let run = run(None);
    let mut model = EvidenceModel::new(SessionId::new(), Arc::new(reader(green)));
    model.load(&run).await;
    (model, run)
}

fn names(model: &EvidenceModel, run: &RunViewState) -> Vec<String> {
    model
        .groups(run)
        .into_iter()
        .flat_map(|g| g.items)
        .map(|i| i.name().to_owned())
        .collect()
}

#[tokio::test]
async fn groups_the_sessions_files_first_then_each_flows_in_run_order() {
    // Given a loaded run whose second flow failed
    let (model, run) = loaded(&green()).await;

    // When its files are grouped
    let groups = model.groups(&run);

    // Then the session's come first, then each flow's by step
    let ids: Vec<&str> = groups.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(ids, ["", "auth.sign-in", "pay.delete-card"]);
    let statuses: Vec<Option<RunResultStatus>> = groups.iter().map(|g| g.status).collect();
    assert_eq!(
        statuses,
        [
            None,
            Some(RunResultStatus::Passed),
            Some(RunResultStatus::Failed)
        ]
    );
    let kinds: Vec<EvidenceItemKind> = groups[0].items.iter().map(|i| i.kind).collect();
    assert_eq!(kinds, [EvidenceItemKind::Log]);
    let steps: Vec<Option<String>> = groups[2]
        .items
        .iter()
        .map(|i| i.step.as_ref().map(StepPath::raw_value))
        .collect();
    let some = |s: &str| Some(s.to_owned());
    assert_eq!(steps, [some("s1/s1"), some("s2"), some("s3"), some("s3")]);
    let divergences: Vec<bool> = groups[2].items.iter().map(|i| i.is_divergence).collect();
    assert_eq!(divergences, [false, false, true, true]);
    assert_eq!(groups[2].bytes(), 260_000);
    assert_eq!(model.count(), 6);
    assert_eq!(model.count_of(EvidenceItemKind::Snapshot), 4);
}

#[tokio::test]
async fn folds_passed_flows_until_theyre_unfolded() {
    // Given a loaded run
    let (mut model, run) = loaded(&green()).await;
    let groups = model.groups(&run);

    // Then only the passed flow starts folded
    let folded: Vec<bool> = groups.iter().map(|g| model.is_folded(g)).collect();
    assert_eq!(folded, [false, true, false]);

    // When two groups are toggled
    model.toggle(&groups[1]);
    model.toggle(&groups[2]);

    // Then their folds flip
    let folded: Vec<bool> = groups.iter().map(|g| model.is_folded(g)).collect();
    assert_eq!(folded, [false, false, true]);
}

#[tokio::test]
async fn filters_by_kind_and_searches_flows_steps_and_intents() {
    // Given a loaded run
    let (mut model, run) = loaded(&green()).await;

    // When only screenshots are asked for
    model.kind = Some(EvidenceItemKind::Screenshot);

    // Then one shows
    assert_eq!(names(&model, &run), ["divergence.png"]);

    // When a step's intent is searched
    model.kind = None;
    model.query = "open the CARD".to_owned();

    // Then that step's file shows
    let paths: Vec<String> = model
        .groups(&run)
        .into_iter()
        .flat_map(|g| g.items)
        .map(|i| i.path)
        .collect();
    assert_eq!(paths, ["pay.delete-card/002-s2.snapshot.json"]);

    // When a flow's name is searched
    // A flow's name; the step a called flow's file shows is the called one's.
    model.query = "Sign in".to_owned();

    // Then that flow's group shows
    let ids: Vec<String> = model.groups(&run).into_iter().map(|g| g.id).collect();
    assert_eq!(ids, ["auth.sign-in"]);
}

#[tokio::test]
async fn starts_on_where_the_failed_flow_stopped_with_its_nearest_elements_and_last_green() {
    // Given a flow that stopped, with an earlier green run
    let green = green();

    // When the evidence loads
    let (model, _) = loaded(&green).await;

    // Then the stop is selected, with its selector, nearest elements and last green
    assert_eq!(
        model.selection.as_deref(),
        Some("pay.delete-card/divergence.png")
    );
    assert_eq!(model.stops().len(), 1);
    let stop = &model.stops()[0];
    assert_eq!(stop.flow_id, card());
    assert_eq!(stop.step, Some(StepPath::from_raw("s3")));
    assert_eq!(
        stop.error.as_ref().map(|e| e.code),
        Some(Code::TargetNotFound)
    );
    assert_eq!(
        stop.definition.as_ref().and_then(|d| d.selector.as_deref()),
        Some(r#"{ role: button, label: "Delete" }"#)
    );
    assert_eq!(
        stop.screenshot
            .as_ref()
            .map(crampet_workspace::evidence::EvidenceItem::name),
        Some("divergence.png")
    );
    let nearest: Vec<&str> = stop.nearest.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(
        nearest,
        [r#"button "Delete card""#, r#"alert "Delete card?""#]
    );
    assert_eq!(stop.last_green, Some(green));
}

#[tokio::test]
async fn previews_a_steps_snapshot_with_the_element_it_matched() {
    // Given a passed step's snapshot selected
    let (mut model, run) = loaded(&green()).await;
    model.selection = Some("pay.delete-card/002-s2.snapshot.json".to_owned());

    // When its preview loads
    model.load_preview(&run).await;

    // Then the matched element is marked
    let Some(Preview::Snapshot(preview)) = model.preview() else {
        panic!("Expected a snapshot, got {:?}", model.preview());
    };
    let titles: Vec<&str> = preview.elements.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, [r#"button "Card""#]);
    let marks: Vec<Option<Mark>> = preview.elements.iter().map(|e| e.mark).collect();
    assert_eq!(marks, [Some(Mark::Matched)]);
}

#[tokio::test]
async fn previews_where_it_stopped_with_the_nearest_elements_marked() {
    // Given the divergence's snapshot selected
    let (mut model, run) = loaded(&green()).await;
    model.selection = Some("pay.delete-card/divergence.snapshot.json".to_owned());

    // When its preview loads
    model.load_preview(&run).await;

    // Then the nearest system elements are marked
    let Some(Preview::Snapshot(preview)) = model.preview() else {
        panic!("Expected a snapshot");
    };
    let nearest: Vec<&str> = preview
        .elements
        .iter()
        .filter(|e| e.mark == Some(Mark::Nearest))
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(nearest, ["e10", "e12"]);
    assert!(preview.elements.iter().all(|e| e.is_system));
}

#[test]
fn a_keyboards_keys_are_marked_as_keys() {
    // Given an app button and a keyboard with a key
    let mut keyboard = node(20, Role::Keyboard, rect(0.0, 600.0, 402.0, 274.0));
    keyboard.children = vec![button(21, "7", 620.0)];

    // When a preview is made
    let preview = SnapshotPreview::new(
        &snapshot(vec![button(1, "Pay", 400.0)], vec![keyboard]),
        None,
    );

    // Then only the key is marked as one
    let keys: Vec<bool> = preview.elements.iter().map(|e| e.is_key).collect();
    assert_eq!(keys, [false, false, true]);
    let titles: Vec<&str> = preview.elements.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, [r#"button "Pay""#, "keyboard", r#"button "7""#]);
}

#[tokio::test]
async fn a_file_that_doesnt_read_says_why() {
    // Given a selected snapshot that isn't there
    let (mut model, run) = loaded(&green()).await;
    model.selection = Some("auth.sign-in/001-s1.snapshot.json".to_owned());

    // When its preview loads
    model.load_preview(&run).await;

    // Then the failure names the file
    let Some(Preview::Failed(message)) = model.preview() else {
        panic!("Expected a failure");
    };
    // The file's path, as this OS spells it.
    let shown = Path::new("auth.sign-in")
        .join("001-s1")
        .display()
        .to_string();
    assert!(message.contains(&shown), "{message}");
}

#[tokio::test]
async fn compares_where_it_stopped_with_the_last_green_run() {
    // Given a stop with an earlier green run
    let (mut model, run) = loaded(&green()).await;

    // When they're compared
    let stop = model.stops()[0].clone();
    model.compare(&stop, &run).await;

    // Then the renamed button shows as removed and added
    let comparison = model.comparison.as_ref().unwrap();
    let matched = comparison
        .green
        .elements
        .iter()
        .find(|e| e.mark == Some(Mark::Matched))
        .map(|e| e.title.as_str());
    assert_eq!(matched, Some(r#"button "Delete""#));
    let (removed, added) = comparison.changes();
    let titles = |elements: Vec<_>| -> Vec<String> {
        elements
            .into_iter()
            .map(|e: crampet_workspace::evidence::PreviewElement| e.title)
            .collect()
    };
    assert_eq!(titles(removed), [r#"button "Delete""#]);
    assert_eq!(titles(added), [r#"button "Delete card""#]);
}

#[tokio::test]
async fn moves_to_a_flow_that_fails_while_the_tab_is_open() {
    // Given a run where nothing has failed yet, on the log
    // Up to the second flow's start: the first passed, so nothing has stopped.
    let running = run(Some(7));
    let mut model = EvidenceModel::new(SessionId::new(), Arc::new(reader(&green())));
    model.load(&running).await;
    assert_eq!(model.stops(), []);
    model.selection = Some("driver.log".to_owned());

    // When the second flow stops
    model.load(&run(None)).await;

    // Then the selection moves to where it stopped
    assert_eq!(
        model.selection.as_deref(),
        Some("pay.delete-card/divergence.png")
    );

    // When a reader on a stop's file gets another load
    // Already on where a flow stopped, a reader stays there.
    model.selection = Some("pay.delete-card/divergence.snapshot.json".to_owned());
    model.load(&run(None)).await;

    // Then the selection stays
    assert_eq!(
        model.selection.as_deref(),
        Some("pay.delete-card/divergence.snapshot.json")
    );
}

#[tokio::test]
async fn where_a_retried_flow_stopped_is_its_last_attempts() {
    // Given a second attempt's screenshot and a stray file
    let mut paths = PATHS.to_vec();
    paths.extend([
        ("pay.delete-card@2/divergence.png", 1),
        ("notes/readme.txt", 1),
    ]);
    let reader = PreviewEvidence::new(&folder(), &paths, HashMap::from([divergence()]), None);
    let run = run(None);
    let mut model = EvidenceModel::new(SessionId::new(), Arc::new(reader));

    // When the evidence loads
    model.load(&run).await;

    // Then the stop shows the last attempt's only
    let stop = &model.stops()[0];
    assert_eq!(
        stop.screenshot.as_ref().map(|s| s.path.as_str()),
        Some("pay.delete-card@2/divergence.png")
    );
    // The first attempt's snapshot isn't where the result stopped.
    assert!(stop.snapshot.is_none());
    assert!(!stop.can_compare());
    let first = model
        .items()
        .iter()
        .find(|i| i.path == "pay.delete-card/divergence.png")
        .unwrap();
    assert!(first.step.is_none());
    let notes = model
        .items()
        .iter()
        .find(|i| i.path == "notes/readme.txt")
        .unwrap();
    assert_eq!(notes.folder(), "");
}

#[tokio::test]
async fn a_green_snapshot_that_doesnt_read_says_why_it_cant_compare() {
    // Given a last green run whose snapshot is gone
    let missing = LastGreenEvidence {
        run: RunId::new(),
        session: SessionId::new(),
        finished_at: SystemTime::now(),
        snapshot: EvidenceFile {
            path: "pay.delete-card/003-s3.snapshot.json".to_owned(),
            bytes: 1,
            file: PathBuf::from("/sessions/gone/artifacts/pay.delete-card/009-s9.snapshot.json"),
        },
    };
    let reader = PreviewEvidence::new(
        &folder(),
        &PATHS,
        HashMap::from([divergence()]),
        Some(missing),
    );
    let run = run(None);
    let mut model = EvidenceModel::new(SessionId::new(), Arc::new(reader));
    model.load(&run).await;
    model.selection = Some("pay.delete-card/divergence.png".to_owned());
    let shown = model.preview().cloned();

    // When they're compared
    let stop = model.stops()[0].clone();
    model.compare(&stop, &run).await;

    // Then the failure shows and the preview stays
    assert!(model.comparison.is_none());
    assert!(
        model
            .comparison_failure
            .as_ref()
            .is_some_and(|f| !f.is_empty())
    );
    assert_eq!(model.preview().cloned(), shown);
}

#[tokio::test]
async fn moves_the_selection_through_the_unfolded_files() {
    // Given the first file selected
    let (mut model, run) = loaded(&green()).await;
    model.selection = Some("driver.log".to_owned());

    // When the selection moves down
    model.move_selection(1, &run);

    // Then it skips the folded flow
    assert_eq!(
        model.selection.as_deref(),
        Some("pay.delete-card/001-s1~s1.snapshot.json")
    );

    // When it moves far up
    model.move_selection(-5, &run);

    // Then it stops at the first
    assert_eq!(model.selection.as_deref(), Some("driver.log"));
}

#[tokio::test]
async fn reads_a_log_from_its_end() {
    // Given a log of two thousand lines
    let file = std::env::temp_dir().join(format!("{}.log", SessionId::new()));
    let text: String = (1..=2_000).fold(String::new(), |mut text, n| {
        writeln!(text, "line {n}").unwrap();
        text
    });
    std::fs::write(&file, text).unwrap();

    // When its tail is read, short and longer than the file
    let lines = EvidenceModel::tail(&file, 3).await.unwrap();
    let all = EvidenceModel::tail(&file, 5_000).await.unwrap();
    std::fs::remove_file(&file).unwrap();

    // Then the last lines come, or all of them
    assert_eq!(lines, ["line 1998", "line 1999", "line 2000"]);
    assert_eq!(all.first().map(String::as_str), Some("line 1"));
}
