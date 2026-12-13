//! The authoring evals (docs/06-agents.md §6) on a copy of the fixture. Gated by `CRAMPET_EVALS=1`
//! since it spends money; `scripts/evals.sh` runs it.
#![cfg(target_os = "macos")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crampet_device::DeviceId;
use crampet_engine::evals::{EvalOptions, EvalReport, EvalSet};
use crampet_engine::{Engine, EngineConfiguration};

use crampet_projects::config::AgentRole;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a simulator and claude, and spends money: CRAMPET_EVALS=1, scripts/evals.sh"]
async fn authoring_evals() {
    if std::env::var("CRAMPET_EVALS").as_deref() != Ok("1") {
        return;
    }
    let started = SystemTime::now();
    let set = EvalSet::from_json(
        &std::fs::read_to_string(repo().join("fixtures/sample-ios-app/evals/authoring.json"))
            .unwrap(),
    )
    .unwrap();
    let only: Option<Vec<String>> = std::env::var("CRAMPET_EVAL_INTENTS")
        .ok()
        .map(|ids| ids.split(',').map(str::to_owned).collect());
    let options = EvalOptions {
        environment: Some("local".to_owned()),
        device: std::env::var("CRAMPET_E2E_DEVICE_ID")
            .ok()
            .map(DeviceId::new),
        models: std::env::var("CRAMPET_EVAL_MODEL")
            .ok()
            .map_or_else(BTreeMap::new, |model| {
                [
                    AgentRole::Planner,
                    AgentRole::Operator,
                    AgentRole::Synthesizer,
                ]
                .into_iter()
                .map(|role| (role, model.clone()))
                .collect()
            }),
        timeout: Some(Duration::from_mins(30)),
    };

    let seconds = started
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let output = repo().join(format!(".build/evals/authoring-{seconds}"));
    let project_folder = output.join("project");
    std::fs::create_dir_all(&project_folder).unwrap();
    let fixture = repo().join("fixtures/sample-ios-app");
    for item in ["SampleApp", "SampleApp.xcodeproj", ".crampet"] {
        copy(&fixture.join(item), &project_folder.join(item));
    }
    let flows = project_folder.join(".crampet/flows");
    let empty_library = || {
        std::fs::remove_dir_all(&flows).unwrap();
        std::fs::create_dir_all(&flows).unwrap();
    };
    empty_library();

    // The fixture's sign-in takes any non-empty credentials.
    let mut environment: BTreeMap<String, String> = std::env::vars().collect();
    environment.insert("TEST_USER_EMAIL".to_owned(), "qa@example.com".to_owned());
    environment.insert(
        "SECRET_TEST_USER_PASSWORD".to_owned(),
        "eval-password".to_owned(),
    );
    let engine = Engine::new(EngineConfiguration::new(
        repo().join(".build/e2e-rust"),
        environment,
    ));
    let project = engine.open_project(&project_folder).await.unwrap();

    let mut rows = Vec::new();
    for intent in &set.intents {
        if only.as_ref().is_some_and(|only| !only.contains(&intent.id)) {
            continue;
        }
        println!("▸ {}: {}", intent.id, intent.intent);
        let row = engine.evaluate_authoring(&project, intent, &options).await;
        println!("  {row:?}");
        rows.push(row);
        // Keep what was saved as evidence, then empty the library so the next intent can't reuse
        // it.
        copy(&flows, &output.join("flows").join(&intent.id));
        empty_library();

        let report = EvalReport::new(started, rows.clone());
        std::fs::write(output.join("report.json"), report.json()).unwrap();
        std::fs::write(output.join("report.md"), report.table()).unwrap();
    }
    let report = EvalReport::new(started, rows);
    println!("\n{}\n{}", output.display(), report.table());
}

/// Copies a file, or a folder and everything in it.
fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            copy(&entry.path(), &to.join(entry.file_name()));
        }
    } else {
        std::fs::copy(from, to).unwrap();
    }
}
