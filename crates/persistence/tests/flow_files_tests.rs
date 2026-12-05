//! FlowFilesTests.swift.

mod support;

use std::fs;
use std::path::PathBuf;

use crampet_flows::{Flow, FlowRepository};
use crampet_persistence::FlowFiles;
use crampet_primitives::FlowId;
use support::{TemporaryFolder, write};

fn fixture_flows() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sample-ios-app/.crampet/flows")
}

fn flow(id: &str, tags: &str) -> String {
    format!(
        "crampet: 0\nid: {id}\nname: Name\nintent: Intent\ntags: {tags}\nsteps:\n  - id: s1\n    \
         intent: Hide it\n    hideKeyboard: {{}}"
    )
}

#[tokio::test]
async fn loads_the_fixture_flows() {
    let library = FlowFiles::new(fixture_flows()).library().await.unwrap();

    assert_eq!(
        library
            .flows
            .iter()
            .map(|flow| flow.id.as_str())
            .collect::<Vec<_>>(),
        [
            "auth.otp",
            "auth.sign-in",
            "auth.sign-in-open-settings",
            "home.details-sheet",
            "pay.delete-card",
            "pay.single-use-card",
        ]
    );
    assert_eq!(
        library.path(&FlowId::new("auth.sign-in-open-settings")),
        Some("auth/sign-in-open-settings.flow.yaml")
    );
}

/// Hand-written flows are kept canonical, so saving one (a heal, say) changes only what changed.
#[tokio::test]
async fn fixture_flows_are_canonical() {
    let library = FlowFiles::new(fixture_flows()).library().await.unwrap();

    for flow in &library.flows {
        let path = library.path(&flow.id).unwrap();
        let text = fs::read_to_string(fixture_flows().join(path)).unwrap();
        assert_eq!(flow.yaml(), text, "{path} isn't canonical");
    }
}

#[tokio::test]
async fn has_no_flows_without_a_folder() {
    let folder = TemporaryFolder::new();
    let files = FlowFiles::new(folder.join("flows"));
    let library = files.library().await.unwrap();
    assert_eq!(library.flows, []);
}

#[tokio::test]
async fn reads_only_flow_files_in_any_folder() {
    let folder = TemporaryFolder::new();
    write(
        &flow("auth.login", "[]"),
        &folder.join("a/b/login.flow.yaml"),
    );
    write("not a flow", &folder.join("a/notes.yaml"));

    let library = FlowFiles::new(folder.path()).library().await.unwrap();

    assert_eq!(
        library
            .flows
            .iter()
            .map(|flow| flow.id.as_str())
            .collect::<Vec<_>>(),
        ["auth.login"]
    );
    assert_eq!(
        library.path(&FlowId::new("auth.login")),
        Some("a/b/login.flow.yaml")
    );
}

#[tokio::test]
async fn reports_a_file_that_doesnt_read() {
    let folder = TemporaryFolder::new();
    write(
        "crampet: 0\nid: auth.login\nnope: 1\n",
        &folder.join("x.flow.yaml"),
    );

    let error = FlowFiles::new(folder.path()).library().await.unwrap_err();

    assert!(error.message.starts_with("x.flow.yaml:3:1:"), "{error}");
}

#[tokio::test]
async fn saves_canonically_where_the_flow_belongs() {
    let folder = TemporaryFolder::new();
    let files = FlowFiles::new(folder.join("flows"));
    let login = Flow::parse(&flow("auth.login", "[]"), None).unwrap();
    files.save(&login).await.unwrap();

    let path = folder.join("flows/auth/login.flow.yaml");
    let text = fs::read_to_string(&path).unwrap();
    let library = files.library().await.unwrap();
    let saved = library.flow(&FlowId::new("auth.login")).unwrap();
    assert_eq!(text, login.yaml());
    assert_eq!(saved, &login);

    // An existing flow stays in its own file.
    let moved = folder.join("flows/elsewhere.flow.yaml");
    fs::rename(&path, &moved).unwrap();
    let tagged = Flow::parse(&flow("auth.login", "[smoke]"), None).unwrap();
    files.save(&tagged).await.unwrap();

    let moved_text = fs::read_to_string(&moved).unwrap();
    assert_eq!(moved_text, tagged.yaml());
    assert!(!path.exists());
}
