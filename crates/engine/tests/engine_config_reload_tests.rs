//! A use case reads `crampet.yaml` again when it starts, so an edit needs no reopening (D45).

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crampet_engine::Engine;
use crampet_primitives::error::Code;

fn edit(project: &Path, text: &str) {
    fs::write(project.join(".crampet/crampet.yaml"), text).unwrap();
}

fn qa_config() -> String {
    format!(
        "crampet: 0\nproject:\n  id: {}\ntargets:\n  ios: {{ project: App.xcodeproj, scheme: App, bundleId: com.example.app }}\nenvironments:\n  qa:\n    vars: [QA_HOST]\n",
        support::PROJECT_ID
    )
}

#[tokio::test]
async fn the_second_call_sees_an_edit_made_after_opening() {
    let project = support::project(Some(""), &BTreeMap::new());
    let engine = support::engine(&[]);
    let opened = engine.open_project(&project).await.unwrap();
    assert_eq!(engine.values(Some("staging"), &opened).unwrap().len(), 4);

    edit(&project, &qa_config());

    // `opened` still holds the old config; the call reads the file again.
    let names: Vec<_> = engine
        .values(Some("qa"), &opened)
        .unwrap()
        .into_iter()
        .map(|value| value.name)
        .collect();
    assert_eq!(names, ["QA_HOST"]);
    assert_eq!(
        engine.values(Some("staging"), &opened).unwrap_err().code,
        Code::InvalidArguments
    );
    assert!(
        Engine::reload(&opened)
            .unwrap()
            .config
            .environment("qa")
            .is_ok()
    );
}

#[tokio::test]
async fn an_invalid_file_fails_only_that_call_and_a_later_call_after_fixing_succeeds() {
    let project = support::project(Some(""), &BTreeMap::new());
    let engine = support::engine(&[]);
    let opened = engine.open_project(&project).await.unwrap();

    edit(&project, "crampet: 0\ntargets: [unclosed\n");
    assert_eq!(
        engine.values(Some("staging"), &opened).unwrap_err().code,
        Code::ConfigInvalid
    );
    assert_eq!(
        engine
            .build(&opened, crampet_primitives::Platform::Ios, false)
            .await
            .unwrap_err()
            .code,
        Code::ConfigInvalid
    );

    edit(&project, &qa_config());
    assert_eq!(engine.values(Some("qa"), &opened).unwrap().len(), 1);
}
