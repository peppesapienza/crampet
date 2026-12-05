//! The flow file is a contract (13 §2, O4). Every flow in the repo reads into a `Flow` and the
//! canonical writer gives its bytes back; `tests/golden/` holds what Swift's `Flows` wrote, once,
//! for what the repo's flows don't cover (every action and key, a point in exponent form) and
//! for `FlowDiff` (its Myers diff on random texts).

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crampet_flows::{Action, Flow, FlowDiff, SelectorKeys, Step, Target};
use crampet_primitives::Point;
use support::{every_core_action, read_lf, repo_root, selector};

/// Every `*.flow.yaml` in the repo: `git ls-files`, or a walk of the tree where git can't see the
/// repo (a docker mount of a worktree).
fn repo_flows() -> Vec<PathBuf> {
    let root = repo_root();
    let listed = Command::new("git")
        .args(["ls-files", "-z", "*.flow.yaml"])
        .current_dir(&root)
        .output()
        .ok()
        .filter(|output| output.status.success());
    let mut found: Vec<PathBuf> = if let Some(output) = listed {
        String::from_utf8(output.stdout)
            .unwrap()
            .split('\0')
            .filter(|path| !path.is_empty())
            .map(|path| root.join(path))
            .collect()
    } else {
        let mut found = Vec::new();
        walk(&root, &mut found);
        found
    };
    found.sort();
    found
}

fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if ![".git", ".build", "target", "node_modules", "DerivedData"].contains(&name.as_str())
            {
                walk(&path, found);
            }
        } else if name.ends_with(Flow::FILE_EXTENSION) {
            found.push(path);
        }
    }
}

#[test]
fn every_flow_in_the_repo_is_written_back_byte_for_byte() {
    let flows = repo_flows();
    // 6 fixture flows when this was written; fewer means the listing missed
    // some.
    assert!(flows.len() >= 6, "found {flows:?}");
    for path in &flows {
        let text = read_lf(path);
        let source = path.display().to_string();
        let flow = Flow::parse(&text, Some(&source)).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(flow.yaml(), text, "{source} isn't written back as it is");
        assert_eq!(Flow::parse(&flow.yaml(), None).unwrap(), flow, "{source}");
    }
}

/// `FlowWritingTests.roundTripsEveryCoreAction`'s flow, and a point Swift spells `1e-05`, as
/// Swift's writer wrote it.
#[test]
fn writes_every_core_action_as_swift_does() {
    let mut flow = every_core_action();
    flow.steps.push(
        Step::new(
            "s13",
            "Tiny point",
            Action::TapOn(Target::new(selector(SelectorKeys {
                point: Some(Point::new(0.00001, 1.0)),
                ..SelectorKeys::default()
            }))),
        )
        .unwrap(),
    );
    let golden = read_lf(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/every-core-action.swift.yaml"),
    );
    assert_eq!(flow.yaml(), golden);
    assert_eq!(Flow::parse(&golden, None).unwrap(), flow);
}

#[derive(serde::Deserialize)]
struct DiffCase {
    base: String,
    patched: String,
    context: usize,
    unified: String,
}

/// 300 random pairs of texts, diffed by Swift's `FlowDiff` (whose `CollectionDifference` picks
/// among equally short edits in its own way).
#[test]
fn diffs_as_swift_does() {
    let json = read_lf(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/diffs.json"));
    let cases: Vec<DiffCase> = serde_json::from_str(&json).unwrap();
    assert_eq!(cases.len(), 300);
    for case in cases {
        assert_eq!(
            FlowDiff::of_texts(&case.base, &case.patched, case.context).unified("f"),
            case.unified,
            "{:?} → {:?}, context {}",
            case.base,
            case.patched,
            case.context
        );
    }
}
