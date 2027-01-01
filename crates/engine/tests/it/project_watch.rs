//! What `crampet run --watch` reruns on.

use crate::support;

use std::fs;
use std::time::Duration;

use crampet_engine::ProjectWatch;
use support::runs::{Setup, set_up};

/// The watch looks once a second, on tokio's clock, which the tests pause.
async fn notices(watch: &ProjectWatch) -> bool {
    tokio::time::timeout(Duration::from_secs(5), watch.changed())
        .await
        .is_ok()
}

#[tokio::test]
async fn an_edited_added_or_removed_flow_and_the_config_are_changes() {
    // Given a watched project
    let (_, _, project) = set_up(Setup::default()).await;
    let flows = project.root.join(".crampet/flows");
    let added = flows.join("new/one.flow.yaml");
    let mut watch = ProjectWatch::new(&project);
    tokio::time::pause();

    let edits: [(&str, &dyn Fn()); 4] = [
        ("an edited flow", &|| {
            fs::write(flows.join("a/home.flow.yaml"), "edited").unwrap();
        }),
        ("an added flow", &|| {
            fs::create_dir_all(added.parent().unwrap()).unwrap();
            fs::write(&added, "added").unwrap();
        }),
        ("a removed flow", &|| fs::remove_file(&added).unwrap()),
        ("the config", &|| {
            fs::write(project.root.join(".crampet/crampet.yaml"), "edited").unwrap();
        }),
    ];
    for (what, edit) in edits {
        watch.mark();

        // When a file it runs on changes
        edit();

        // Then it notices
        assert!(notices(&watch).await, "{what}");
    }
}

#[tokio::test]
async fn other_files_and_no_change_are_not_noticed() {
    // Given a watched project
    let (_, _, project) = set_up(Setup::default()).await;
    let watch = ProjectWatch::new(&project);
    tokio::time::pause();
    assert!(!notices(&watch).await, "nothing has changed");

    // When a file that isn't a flow appears
    fs::write(project.root.join(".crampet/flows/notes.txt"), "not a flow").unwrap();

    // Then it stays quiet
    assert!(!notices(&watch).await);
}
