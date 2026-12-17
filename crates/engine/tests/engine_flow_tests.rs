//! Browsing and editing a project's flows through Engine, as the app's
//! Flows screen does (#42).

mod support;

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

async fn ids(engine: &Engine, project: &Project) -> Vec<FlowId> {
    engine
        .all_flows(project)
        .await
        .unwrap()
        .into_iter()
        .map(|flow| flow.id)
        .collect()
}

#[tokio::test]
async fn all_flows_have_their_steps() {
    let engine = support::engine(&[]);
    let project = open(&engine).await;

    let all = engine.all_flows(&project).await.unwrap();

    assert_eq!(
        ids(&engine, &project).await,
        [FlowId::new("account.settings"), FlowId::new("auth.sign-in")]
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
    let engine = support::engine(&[]);
    let project = open(&engine).await;
    let edited = SIGN_IN.replace("tags: [auth, smoke]", "tags: [auth]");
    // Not canonical: a comment and a block-style list.
    let loose = edited.replace("tags: [auth]", "# edited\ntags:\n  - auth");

    let saved = engine
        .save_flow(&loose, Some(&FlowId::new("auth.sign-in")), &project)
        .await
        .unwrap();

    assert_eq!(saved.tags, ["auth"]);
    let file = project.root.join(".crampet/flows/auth/sign-in.flow.yaml");
    assert_eq!(fs::read_to_string(file).unwrap(), edited);
    assert_eq!(
        engine.all_flows(&project).await.unwrap().last(),
        Some(&saved)
    );
}

#[tokio::test]
async fn a_flow_that_doesnt_read_is_not_saved() {
    let engine = support::engine(&[]);
    let project = open(&engine).await;
    let file = project.root.join(".crampet/flows/auth/sign-in.flow.yaml");

    let error = engine
        .save_flow(&SIGN_IN.replace("tapOn:", "tapOnn:"), None, &project)
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::FlowInvalid);
    assert_eq!(fs::read_to_string(file).unwrap(), SIGN_IN);
}

#[tokio::test]
async fn the_id_of_a_flow_being_edited_cant_change() {
    let engine = support::engine(&[]);
    let project = open(&engine).await;
    let renamed = SIGN_IN.replace("id: auth.sign-in", "id: auth.log-in");

    let error = engine
        .check_flow(&renamed, Some(&FlowId::new("auth.sign-in")), &project)
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::FlowInvalid);
    assert_eq!(
        ids(&engine, &project).await,
        [FlowId::new("account.settings"), FlowId::new("auth.sign-in")]
    );
}

#[tokio::test]
async fn a_call_to_a_missing_flow_is_refused() {
    let engine = support::engine(&[]);
    let project = open(&engine).await;
    let dangling = SETTINGS.replace("ref: auth.sign-in", "ref: auth.nope");

    let error = engine
        .check_flow(&dangling, Some(&FlowId::new("account.settings")), &project)
        .await
        .unwrap_err();

    assert_eq!(error.code, Code::FlowInvalid);
}

#[tokio::test]
async fn last_results_are_the_latest_per_flow() {
    let engine = support::engine(&[]);
    let project = open(&engine).await;
    let runs = SqliteRunRepository::new(engine.index().unwrap());
    let start = SystemTime::UNIX_EPOCH + Duration::from_hours(497_750);
    let run = insert(&runs, project.id(), start).await;
    let later = insert(&runs, project.id(), start + Duration::from_mins(10)).await;
    let texts = HashMap::from([(FlowId::new("auth.sign-in"), "a: 1\n".to_owned())]);
    runs.append(
        &result("auth.sign-in", RunResultStatus::Failed),
        &texts,
        start + Duration::from_secs(10),
        &run.id,
    )
    .await
    .unwrap();
    runs.append(
        &result("auth.sign-in", RunResultStatus::Passed),
        &texts,
        start + Duration::from_secs(610),
        &later.id,
    )
    .await
    .unwrap();

    let last = engine.last_results(&project).await.unwrap();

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
