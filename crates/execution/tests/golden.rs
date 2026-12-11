//! Not in the Swift suite: the port against the Swift build's own answers, recorded once
//! in `golden/`.
//! - `selector-table.tsv`: for each step of the fixture's flows with a selector, what Swift's
//!   `SelectorMatcher` matched (and `nearest` found) on each screen of `snapshots.json`: the
//!   sample app's screens as the driver normalises them, built after its `SwiftUI`, and the fake
//!   journey `runner_tests` runs on.
//! - `serde.tsv`: run results, divergences and runs as Swift's `Codable` writes them
//!   (`JSONEncoder.sessionFiles`), compared byte for byte once whole floats are spelt as Swift
//!   spells them (`44`, not `44.0`).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crampet_device::Snapshot;
use crampet_execution::{
    Divergence, HealMode, Match, Run, RunResult, RunResultStatus, RunSetup, RunStatus,
    SelectorMatcher, Source, StepPath, StepResult, StepStatus, StepWarning, Trigger,
};
use crampet_flows::{Flow, Target, Variable};
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn golden(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/golden")
            .join(name),
    )
    .unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn snapshots() -> BTreeMap<String, Snapshot> {
    serde_json::from_str(&golden("snapshots.json")).expect("the snapshots decode")
}

fn describe(found: &Match<'_>) -> String {
    match found {
        Match::One(node) => format!("one {}", node.r#ref),
        Match::None => "none".to_owned(),
        Match::Ambiguous(nodes) => format!(
            "ambiguous {}",
            nodes
                .iter()
                .map(|n| n.r#ref.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

/// The fixture's flows, by path order.
fn fixture_flows() -> Vec<Flow> {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sample-ios-app/.crampet/flows");
    let mut paths = Vec::new();
    let mut folders = vec![root];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.to_string_lossy().ends_with(".flow.yaml") {
                paths.push(path);
            }
        }
    }
    paths.sort();
    paths
        .iter()
        .map(|path| Flow::parse(&std::fs::read_to_string(path).unwrap(), None).unwrap())
        .collect()
}

#[test]
fn the_matcher_answers_as_swift_for_every_fixture_selector() {
    let snapshots = snapshots();
    let matcher = SelectorMatcher::new(|variable| match variable {
        Variable::Value(name) if name == "TEST_USER_EMAIL" => Ok("qa@example.com".to_owned()),
        Variable::RunId => Ok("run-1".to_owned()),
        Variable::Platform => Ok("ios".to_owned()),
        _ => Err(CrampetError::new(
            Code::InvalidArguments,
            format!("no {variable}"),
        )),
    });
    let table = golden("selector-table.tsv");
    let mut rows = table.lines();
    assert_eq!(
        rows.next(),
        Some("flow\tstep\tscreen\tmatch\tsource\tnearest")
    );
    let expected: HashMap<(String, String, String), String> = rows
        .map(|row| {
            let mut columns = row.splitn(4, '\t');
            let mut next = || columns.next().unwrap().to_owned();
            ((next(), next(), next()), next())
        })
        .collect();
    let screens: Vec<&String> = {
        // The generator's order: the screens in `snapshots.json` are keyed by name.
        let mut screens: Vec<&String> = snapshots.keys().collect();
        screens.sort();
        screens
    };
    let mut compared = 0;
    for flow in fixture_flows() {
        for step in &flow.steps {
            let target = step
                .action
                .target()
                .cloned()
                .or_else(|| step.action.selector().map(|s| Target::new(s.clone())));
            let Some(target) = target.filter(|t| t.selector.point.is_none()) else {
                continue;
            };
            for name in &screens {
                let snapshot = &snapshots[*name];
                let (answer, source) = match matcher.matching_target(&target, snapshot) {
                    Ok((found, Source::Selector)) => (describe(&found), "selector".to_owned()),
                    Ok((found, Source::Fallback(index))) => {
                        (describe(&found), format!("fallback{index}"))
                    }
                    Err(error) => (format!("error {}", error.code), "-".to_owned()),
                };
                let nearest: Vec<String> = matcher
                    .nearest(&target.selector, snapshot, 3)
                    .iter()
                    .map(|candidate| {
                        let likenesses: Vec<String> = candidate
                            .likenesses
                            .iter()
                            .map(|l| {
                                let key = l.key.map_or("role", |key| key.as_str());
                                let kind = match l.kind {
                                    crampet_execution::LikenessKind::Equal => "equal",
                                    crampet_execution::LikenessKind::Contains => "contains",
                                    crampet_execution::LikenessKind::ContainedIn => "containedIn",
                                    crampet_execution::LikenessKind::SharesWord => "sharesWord",
                                    crampet_execution::LikenessKind::Role => "role",
                                };
                                format!("{key}.{kind}")
                            })
                            .collect();
                        format!("{}:{}", candidate.node.r#ref, likenesses.join("+"))
                    })
                    .collect();
                let nearest = if nearest.is_empty() {
                    "-".to_owned()
                } else {
                    nearest.join(" ")
                };
                let key = (flow.id.to_string(), step.id.to_string(), (*name).clone());
                let swift = expected
                    .get(&key)
                    .unwrap_or_else(|| panic!("no Swift answer for {key:?}"));
                assert_eq!(
                    format!("{answer}\t{source}\t{nearest}"),
                    *swift,
                    "{} {} on {name}",
                    flow.id,
                    step.id
                );
                compared += 1;
            }
        }
    }
    assert_eq!(compared, expected.len(), "every row of the table");
}

#[test]
fn every_recorded_snapshot_round_trips() {
    // One `"name":{…}` per line, as the generator writes them.
    let raw = golden("snapshots.json");
    let entries = raw
        .strip_prefix('{')
        .and_then(|raw| raw.strip_suffix("}\n"))
        .expect("one object");
    let lines: Vec<&str> = entries.split(",\n").collect();
    assert_eq!(lines.len(), snapshots().len());
    for line in lines {
        let (name, swift) = line.split_once(':').unwrap();
        let snapshot: Snapshot = serde_json::from_str(swift).unwrap();
        assert_eq!(swift_json(&snapshot), swift, "{name}");
    }
}

/// Whole floats as integers, so `44.0` is spelt `44` as Swift's `JSONEncoder` does.
fn swift_spelling(value: Value) -> Value {
    match value {
        Value::Number(number) => match number.as_f64() {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "the guard keeps it inside i64"
            )]
            Some(float) if number.is_f64() && float.fract() == 0.0 && float.abs() < 1e15 => {
                Value::from(float as i64)
            }
            _ => Value::Number(number),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(swift_spelling).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, swift_spelling(value)))
                .collect(),
        ),
        other => other,
    }
}

/// The JSON Swift's `JSONEncoder.sessionFiles` would write: sorted keys (sorted here, as the maps
/// keep insertion order under `preserve_order`), whole floats without `.0`.
fn swift_json<T: Serialize>(value: &T) -> String {
    let mut value = swift_spelling(serde_json::to_value(value).unwrap());
    value.sort_all_objects();
    value.to_string()
}

/// Decodes the Swift line `name` as `T`, checks it re-encodes byte for byte, and returns it.
fn round_trip<T: Serialize + DeserializeOwned>(name: &str) -> T {
    let serde = golden("serde.tsv");
    let swift = serde
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{name}\t")))
        .unwrap_or_else(|| panic!("no {name} in serde.tsv"));
    let value: T = serde_json::from_str(swift).unwrap_or_else(|error| panic!("{name}: {error}"));
    assert_eq!(swift_json(&value), swift, "{name}");
    value
}

#[test]
fn results_encode_as_swift_does() {
    let paths: Vec<StepPath> = round_trip("stepPaths");
    assert_eq!(paths[0], StepPath::PRECONDITIONS);
    assert_eq!(paths[2].to_string(), "s1/s3");
    let _: Vec<StepStatus> = round_trip("stepStatuses");
    let warnings: Vec<StepWarning> = round_trip("warnings");
    assert_eq!(warnings[0], StepWarning::SelectorDrift { fallback: 1 });
    assert_eq!(warnings[1], StepWarning::NoEffect);
    let passed: StepResult = round_trip("stepPassed");
    assert_eq!(passed.screenshot.as_deref(), Some(&b"png"[..]));
    assert_eq!(passed.duration, std::time::Duration::from_millis(1234));
    let skipped: StepResult = round_trip("stepSkipped");
    assert_eq!(skipped.status, StepStatus::Skipped);
    let _: Vec<RunResultStatus> = round_trip("runStatuses");
    let divergence: Divergence = round_trip("divergence");
    assert_eq!(divergence.screenshot.as_deref(), Some(&[0, 1, 2, 255][..]));
    let _: Divergence = round_trip("divergenceBare");
    let _: RunResult = round_trip("runPassed");
    let failed: RunResult = round_trip("runFailed");
    assert_eq!(
        failed.duration,
        std::time::Duration::from_nanos(1_500_000_001)
    );
}

#[test]
fn runs_encode_as_swift_does() {
    let _: Vec<RunStatus> = round_trip("runStatusesRun");
    let _: Vec<Trigger> = round_trip("triggers");
    let _: Vec<HealMode> = round_trip("healModes");
    let _: RunSetup = round_trip("setup");
    let _: RunSetup = round_trip("setupBare");
    let run: Run = round_trip("run");
    assert_eq!(run.status, RunStatus::Completed);
    let running: Run = round_trip("runRunning");
    assert_eq!(running.finished_at, None);
}
