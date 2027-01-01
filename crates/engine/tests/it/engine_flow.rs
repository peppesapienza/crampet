//! Browsing and editing a project's flows through Engine, as the app's
//! Flows screen does (#42).

use crate::support;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::time::{Duration, SystemTime};

use crampet_device::{DeviceLocale, OsVersion};
use crampet_engine::Engine;
use crampet_execution::{
    HealMode, Run, RunRepository, RunResult, RunResultStatus, RunSetup, Trigger,
};
use crampet_persistence::SqliteRunRepository;
use crampet_primitives::error::Code;
use crampet_primitives::{FlowId, Platform, ProjectId};
use crampet_projects::Project;
use support::flows::{SETTINGS, SIGN_IN, files};

fn flows() -> BTreeMap<String, String> {
    files(&[
        ("auth/sign-in.flow.yaml", SIGN_IN),
        ("settings.flow.yaml", SETTINGS),
    ])
}

async fn open(engine: &Engine) -> Project {
    engine
        .open_project(&support::project(None, &flows()))
        .await
        .unwrap()
}

#[tokio::test]
async fn all_flows_come_in_id_order_with_their_steps() {
    // Given a project with two flows
    let engine = support::engine(&[]);
    let project = open(&engine).await;

    // When all flows are listed
    let all = engine.all_flows(&project).await.unwrap();

    // Then both come with their steps
    let ids: Vec<&FlowId> = all.iter().map(|flow| &flow.id).collect();
    assert_eq!(
        ids,
        [
            &FlowId::new("account.settings"),
            &FlowId::new("auth.sign-in")
        ]
    );
    assert_eq!(
        all.iter().map(|f| f.steps.len()).collect::<Vec<_>>(),
        [1, 1]
    );
    assert_eq!(all[1].tags, ["auth", "smoke"]);
    assert_eq!(
        Engine::flows_folder(&project),
        project.root.join(".crampet").join("flows")
    );
}

#[tokio::test]
async fn saving_writes_the_canonical_text_to_the_flows_file() {
    // Given an edit that isn't canonical: a comment and a block-style list
    let engine = support::engine(&[]);
    let project = open(&engine).await;
    let edited = SIGN_IN.replace("tags: [auth, smoke]", "tags: [auth]");
    let loose = edited.replace("tags: [auth]", "# edited\ntags:\n  - auth");

    // When it is saved
    let saved = engine
        .save_flow(&loose, Some(&FlowId::new("auth.sign-in")), &project)
        .await
        .unwrap();

    // Then the file holds the canonical text
    assert_eq!(saved.tags, ["auth"]);
    let file = project.root.join(".crampet/flows/auth/sign-in.flow.yaml");
    assert_eq!(fs::read_to_string(file).unwrap(), edited);
    assert_eq!(
        engine.all_flows(&project).await.unwrap().last(),
        Some(&saved)
    );
}

#[tokio::test]
async fn a_flow_that_doesnt_check_is_neither_accepted_nor_saved() {
    // Given edits that break a flow
    let engine = support::engine(&[]);
    let project = open(&engine).await;
    let file = project.root.join(".crampet/flows/auth/sign-in.flow.yaml");
    for (name, text, id) in [
        (
            "it doesn't read",
            SIGN_IN.replace("tapOn:", "tapOnn:"),
            "auth.sign-in",
        ),
        (
            "its id changed",
            SIGN_IN.replace("id: auth.sign-in", "id: auth.log-in"),
            "auth.sign-in",
        ),
        (
            "it calls a missing flow",
            SETTINGS.replace("ref: auth.sign-in", "ref: auth.nope"),
            "account.settings",
        ),
    ] {
        let id = FlowId::new(id);

        // When it is checked and saved
        let checked = engine.check_flow(&text, Some(&id), &project).await;
        let saved = engine.save_flow(&text, Some(&id), &project).await;

        // Then both refuse it and the file is unchanged
        assert_eq!(checked.unwrap_err().code, Code::FlowInvalid, "{name}");
        assert_eq!(saved.unwrap_err().code, Code::FlowInvalid, "{name}");
        assert_eq!(fs::read_to_string(&file).unwrap(), SIGN_IN, "{name}");
        assert_eq!(engine.all_flows(&project).await.unwrap().len(), 2, "{name}");
    }
}

/// A run at `at` in which `auth.sign-in` ended `status`.
async fn record(
    runs: &SqliteRunRepository,
    project: &ProjectId,
    status: RunResultStatus,
    at: SystemTime,
) -> Run {
    let run = insert(runs, project, at).await;
    let texts = HashMap::from([(FlowId::new("auth.sign-in"), "a: 1\n".to_owned())]);
    let result = result("auth.sign-in", status);
    runs.append(&result, &texts, at + Duration::from_secs(10), &run.id)
        .await
        .unwrap();
    run
}

#[tokio::test]
async fn last_results_are_the_latest_per_flow() {
    // Given a flow that failed, then passed
    let engine = support::engine(&[]);
    let project = open(&engine).await;
    let runs = SqliteRunRepository::new(engine.index().unwrap());
    let start = SystemTime::UNIX_EPOCH + Duration::from_hours(497_750);
    record(&runs, project.id(), RunResultStatus::Failed, start).await;
    let at = start + Duration::from_mins(10);
    let later = record(&runs, project.id(), RunResultStatus::Passed, at).await;

    // When the last results are read
    let last = engine.last_results(&project).await.unwrap();

    // Then only the later one, and nothing for a flow that never ran
    assert_eq!(
        last.keys().cloned().collect::<Vec<_>>(),
        [FlowId::new("auth.sign-in")]
    );
    let latest = &last[&FlowId::new("auth.sign-in")];
    assert_eq!(latest.status, RunResultStatus::Passed);
    assert_eq!(latest.run_id, later.id);
}

async fn insert(runs: &SqliteRunRepository, project: &ProjectId, at: SystemTime) -> Run {
    let setup = RunSetup {
        platform: Platform::Ios,
        device_name: "iPhone 17".to_owned(),
        os_name: "iOS".to_owned(),
        os_version: OsVersion::new(vec![27, 0]),
        locale: DeviceLocale::standard(),
        services_off: std::collections::BTreeSet::new(),
        build: None,
        revision: None,
        trigger: Trigger::App,
        environment: None,
        heal_mode: HealMode::Off,
    };
    let run = Run::new(
        project.clone(),
        crampet_primitives::SessionId::new(),
        setup,
        at,
    );
    runs.insert(&run).await.unwrap();
    run
}

fn result(flow: &str, status: RunResultStatus) -> RunResult {
    RunResult {
        flow_id: FlowId::new(flow),
        status,
        duration: Duration::from_secs(1),
        steps: Vec::new(),
        divergence: None,
    }
}
