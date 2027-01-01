//! A snapshot as an evidence file, one element per line (D65).

use crate::support;

use std::fs;

use crampet_device::{ElementNode, ElementRef, Snapshot, Traits};
use crampet_execution::{EvidenceContents, EvidenceFile};
use crampet_persistence::SessionFolder;
use crampet_primitives::error::Code;
use crampet_primitives::{Rect, Role, Size};
use support::{TemporaryFolder, since_1970};

fn frame() -> Rect {
    Rect::new(0.0, 0.0, 402.0, 874.0)
}

/// An app with a disabled button two levels down, under an alert with its own button.
fn snapshot() -> Snapshot {
    let mut button = ElementNode::new(ElementRef::new(3), Role::Button, "button", frame());
    button.label = Some("Continue".to_owned());
    button.traits = Traits::NONE;
    let mut container = ElementNode::new(ElementRef::new(2), Role::Container, "other", frame());
    container.children = vec![button];
    let mut text = ElementNode::new(ElementRef::new(4), Role::StaticText, "staticText", frame());
    text.text = Some("Sign in".to_owned());
    let mut root = ElementNode::new(
        ElementRef::new(1),
        Role::Application,
        "application",
        frame(),
    );
    root.children = vec![container, text];
    let mut ok = ElementNode::new(ElementRef::new(6), Role::Button, "button", frame());
    ok.label = Some("OK".to_owned());
    let mut alert = ElementNode::new(ElementRef::new(5), Role::Alert, "alert", frame());
    alert.label = Some("Wrong PIN".to_owned());
    alert.children = vec![ok];
    Snapshot {
        generation: 3,
        app_id: "app".to_owned(),
        root,
        system: vec![alert],
        screen: Size::new(402.0, 874.0),
        taken_at: since_1970(1_793_187_027.0),
    }
}

/// Writes `snapshot` as `write_evidence` does, at `s1.snapshot.json` in a session's artifacts.
fn written(folder: &TemporaryFolder, snapshot: Snapshot) -> std::path::PathBuf {
    let session = SessionFolder::new(folder.path());
    session
        .write_evidence(&[EvidenceFile {
            path: "s1.snapshot.json".to_owned(),
            contents: EvidenceContents::Snapshot(Box::new(snapshot)),
        }])
        .unwrap();
    session.artifacts().join("s1.snapshot.json")
}

#[test]
fn a_snapshot_is_written_one_element_per_line_and_read_back() {
    // Given an app tree under an alert
    let folder = TemporaryFolder::new();

    // When written as evidence
    let file = written(&folder, snapshot());

    // Then each element is a line (D65)
    let frame = r#"{"height":874,"width":402,"x":0,"y":0}"#;
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        format!(
            "{{\"appID\":\"app\",\"generation\":3,\"screen\":{{\"height\":874,\"width\":402}},\
             \"takenAt\":\"2026-10-28T11:30:27Z\",\"elements\":[\n\
             {{\"frame\":{frame},\"nativeType\":\"application\",\"ref\":\"e1\",\"role\":\"application\"}},\n\
             {{\"frame\":{frame},\"nativeType\":\"other\",\"parent\":\"e1\",\"ref\":\"e2\",\"role\":\"container\"}},\n\
             {{\"frame\":{frame},\"label\":\"Continue\",\"nativeType\":\"button\",\"parent\":\"e2\",\"ref\":\"e3\",\
             \"role\":\"button\",\"traits\":0}},\n\
             {{\"frame\":{frame},\"nativeType\":\"staticText\",\"parent\":\"e1\",\"ref\":\"e4\",\
             \"role\":\"staticText\",\"text\":\"Sign in\"}}\n\
             ],\"system\":[\n\
             {{\"frame\":{frame},\"label\":\"Wrong PIN\",\"nativeType\":\"alert\",\"ref\":\"e5\",\"role\":\"alert\"}},\n\
             {{\"frame\":{frame},\"label\":\"OK\",\"nativeType\":\"button\",\"parent\":\"e5\",\"ref\":\"e6\",\
             \"role\":\"button\"}}\n\
             ]}}\n"
        )
    );

    // And the trees read back
    assert_eq!(SessionFolder::snapshot(&file).unwrap(), snapshot());
}

#[test]
fn a_file_that_isnt_a_snapshot_is_an_error() {
    // Given files that don't hold one app tree
    let no_tree = "{\"appID\":\"app\",\"generation\":1,\"screen\":{\"height\":1,\"width\":1},\
                   \"takenAt\":\"2026-10-28T11:30:27Z\",\"elements\":[],\"system\":[]}";
    for (name, text) in [("no app tree", no_tree), ("not JSON", "log")] {
        let folder = TemporaryFolder::new();
        let file = folder.join("s1.snapshot.json");
        fs::write(&file, text).unwrap();

        // When / Then reading it fails
        let error = SessionFolder::snapshot(&file).expect_err(name);
        assert_eq!(error.code, Code::StorageFailed, "{name}");
    }
}
