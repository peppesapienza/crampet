use crate::support;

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
async fn the_fixture_flows_load() {
    // When the fixture's folder is loaded
    let library = FlowFiles::new(fixture_flows()).library().await.unwrap();

    // Then every flow is there, with its path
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

#[tokio::test]
async fn a_missing_folder_has_no_flows() {
    // Given no flows folder
    let folder = TemporaryFolder::new();
    let files = FlowFiles::new(folder.join("flows"));

    // When loaded
    let library = files.library().await.unwrap();

    // Then there are none
    assert_eq!(library.flows, []);
}

#[tokio::test]
async fn only_flow_files_are_read_in_any_subfolder() {
    // Given a nested flow and another file
    let folder = TemporaryFolder::new();
    write(
        &flow("auth.login", "[]"),
        &folder.join("a/b/login.flow.yaml"),
    );
    write("not a flow", &folder.join("a/notes.yaml"));

    // When loaded
    let library = FlowFiles::new(folder.path()).library().await.unwrap();

    // Then only the flow is read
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
async fn a_file_that_doesnt_read_is_named() {
    // Given a broken flow file
    let folder = TemporaryFolder::new();
    write(
        "crampet: 0\nid: auth.login\nnope: 1\n",
        &folder.join("x.flow.yaml"),
    );

    // When loaded
    let error = FlowFiles::new(folder.path()).library().await.unwrap_err();

    // Then the error names the file and line
    assert!(error.message.starts_with("x.flow.yaml:3:1:"), "{error}");
}

#[tokio::test]
async fn a_new_flow_is_saved_canonically_where_its_id_implies() {
    // Given no flows folder
    let folder = TemporaryFolder::new();
    let files = FlowFiles::new(folder.join("flows"));
    let login = Flow::parse(&flow("auth.login", "[]"), None).unwrap();

    // When a flow is saved
    files.save(&login).await.unwrap();

    // Then it's written canonically and loads back
    let text = fs::read_to_string(folder.join("flows/auth/login.flow.yaml")).unwrap();
    assert_eq!(text, login.yaml());
    let library = files.library().await.unwrap();
    assert_eq!(library.flow(&FlowId::new("auth.login")).unwrap(), &login);
}

#[tokio::test]
async fn an_existing_flow_is_saved_in_its_own_file() {
    // Given a flow in a file its id doesn't imply
    let folder = TemporaryFolder::new();
    let moved = folder.join("flows/elsewhere.flow.yaml");
    write(&flow("auth.login", "[]"), &moved);
    let files = FlowFiles::new(folder.join("flows"));
    let tagged = Flow::parse(&flow("auth.login", "[smoke]"), None).unwrap();

    // When a new version is saved
    files.save(&tagged).await.unwrap();

    // Then that file has it, and no other is made
    assert_eq!(fs::read_to_string(&moved).unwrap(), tagged.yaml());
    assert!(!folder.join("flows/auth/login.flow.yaml").exists());
}
