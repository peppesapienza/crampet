//! What `crampet run --watch` reruns on.

mod support;

use std::fs;
use std::time::Duration;

use crampet_engine::ProjectWatch;
use support::runs::{Setup, set_up};

async fn notices(watch: &ProjectWatch) -> bool {
    tokio::time::timeout(Duration::from_millis(1500), watch.changed())
        .await
        .is_ok()
}

#[tokio::test]
async fn an_edited_added_or_removed_flow_and_the_config_are_changes() {
    let (_, _, project) = set_up(Setup::default()).await;
    let flows = project.root.join(".crampet/flows");
    let added = flows.join("new/one.flow.yaml");
    let mut watch = ProjectWatch::new(&project);
    assert!(!notices(&watch).await, "nothing has changed");

    let edits: [&dyn Fn(); 4] = [
        &|| fs::write(flows.join("a/home.flow.yaml"), "edited").unwrap(),
        &|| {
            fs::create_dir_all(added.parent().unwrap()).unwrap();
            fs::write(&added, "added").unwrap();
        },
        &|| fs::remove_file(&added).unwrap(),
        &|| fs::write(project.root.join(".crampet/crampet.yaml"), "edited").unwrap(),
    ];
    for edit in edits {
        watch.mark();
        edit();
        assert!(notices(&watch).await);
    }

    watch.mark();
    fs::write(flows.join("notes.txt"), "not a flow").unwrap();
    assert!(!notices(&watch).await);
}
