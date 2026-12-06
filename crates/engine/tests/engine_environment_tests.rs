//! `EngineEnvironmentTests.swift`: importing and listing an environment's values through
//! Engine, as the CLI and the app do.

mod support;

use std::collections::BTreeMap;
use std::fs;

use crampet_engine::ValueSummary;
use crampet_engine::value_summary::{Kind, Source};
use crampet_primitives::error::Code;

const PASSWORD: &str = "correct horse battery staple";

fn summary(name: &str, kind: Kind, sources: &[Source]) -> ValueSummary {
    ValueSummary {
        name: name.to_owned(),
        kind,
        sources: sources.to_vec(),
    }
}

#[tokio::test]
async fn importing_writes_the_environments_file() {
    let project = support::project(None, &BTreeMap::new());
    let source = project.join("ci.env");
    fs::write(
        &source,
        "SECRET_PIN=1234\nTEST_USER_EMAIL=\"qa@example.com\"\n",
    )
    .unwrap();
    let engine = support::engine(&[]);
    let opened = engine.open_project(&project).await.unwrap();

    let imported = engine
        .import_environment(&source, "staging", &opened)
        .unwrap();

    assert_eq!(imported, ["SECRET_PIN", "TEST_USER_EMAIL"]);
    assert_eq!(
        fs::read_to_string(project.join(".crampet/env/staging.env")).unwrap(),
        "SECRET_PIN=1234\nTEST_USER_EMAIL=qa@example.com\n"
    );
    assert!(
        fs::read_to_string(project.join(".crampet/.gitignore"))
            .unwrap()
            .contains("env/*.env")
    );
}

#[tokio::test]
async fn listing_shows_names_and_where_they_come_from() {
    let project = support::project(
        Some("SECRET_PIN=1111\nSECRET_TEST_USER_PASSWORD=from-file\nTEST_USER_EMAIL=qa\n"),
        &BTreeMap::new(),
    );
    let engine = support::engine(&[
        ("SECRET_TEST_USER_PASSWORD", PASSWORD),
        ("SECRET_API_TOKEN", "abc"),
        ("TEST_USER_EMAIL", "ci"),
        ("HOME", "/Users/qa"),
    ]);
    let opened = engine.open_project(&project).await.unwrap();

    let values = engine.values(Some("staging"), &opened).unwrap();

    assert_eq!(
        values,
        [
            summary("API_HOST", Kind::Variable, &[]),
            summary("API_TOKEN", Kind::Secret, &[Source::Environment]),
            summary("PIN", Kind::Secret, &[Source::File]),
            summary(
                "TEST_USER_EMAIL",
                Kind::Variable,
                &[Source::Environment, Source::File]
            ),
            summary(
                "TEST_USER_PASSWORD",
                Kind::Secret,
                &[Source::Environment, Source::File]
            ),
        ]
    );
    // Without an environment, only `SECRET_<NAME>` env vars.
    assert_eq!(
        engine.values(None, &opened).unwrap(),
        [
            summary("API_TOKEN", Kind::Secret, &[Source::Environment]),
            summary("TEST_USER_PASSWORD", Kind::Secret, &[Source::Environment]),
        ]
    );
    assert!(!format!("{engine:#?}").contains(PASSWORD));
    assert!(!format!("{engine:?}").contains(PASSWORD));
}

#[tokio::test]
async fn an_undeclared_environment_is_an_error() {
    let project = support::project(None, &BTreeMap::new());
    let source = project.join("ci.env");
    fs::write(&source, "SECRET_PIN=1234\n").unwrap();
    let engine = support::engine(&[]);
    let opened = engine.open_project(&project).await.unwrap();

    let error = engine
        .import_environment(&source, "prod", &opened)
        .unwrap_err();

    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(error.message, "No environment `prod` in crampet.yaml");
}

#[tokio::test]
async fn a_project_whose_folder_is_gone_is_an_error() {
    let project = support::project(None, &BTreeMap::new());
    let source = support::folder().join("ci.env");
    fs::write(&source, "SECRET_PIN=1234\n").unwrap();
    let engine = support::engine(&[]);
    let opened = engine.open_project(&project).await.unwrap();
    fs::remove_dir_all(&project).unwrap();

    let error = engine
        .import_environment(&source, "staging", &opened)
        .unwrap_err();

    assert_eq!(error.code, Code::InvalidArguments);
    // Nothing is written where the project was.
    assert!(!project.exists());
}
