//! The serde shapes against what Swift's `Codable` writes for the same values.
//! `fixtures/swift-codable.tsv` is what the Swift build's types wrote, encoded as its session files
//! were (sorted keys, ISO 8601 dates). Each line is decoded, re-encoded and compared as JSON
//! values: key order and how a whole float is spelled (`44` against `44.0`) are the writer's
//! business (Persistence), not the shape's.

use std::collections::HashMap;
use std::time::{Duration, UNIX_EPOCH};

use crampet_device::trace::{AlertResponse, Check, Entry, Kind, Outcome, WaitState};
use crampet_device::{
    ActionOutcome, AlertAction, CrashReport, DeviceAlert, DeviceInfo, DeviceSettings, DeviceSpec,
    DeviceState, ElementAction, ElementQuery, ElementRef, ElementTarget, InteractionTrace,
    Interruption, LogLine, Method, ScrollDirection, Snapshot, Traits, UiDriverHealth,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn golden() -> HashMap<String, String> {
    include_str!("../fixtures/swift-codable.tsv")
        .lines()
        .map(|line| {
            let (name, json) = line.split_once('\t').expect("name<TAB>json");
            (name.to_owned(), json.to_owned())
        })
        .collect()
}

/// Whole floats as integers, so `44.0` and `44` compare equal.
fn normalized(value: Value) -> Value {
    match value {
        Value::Number(number) => match number.as_f64() {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "the guard keeps it inside i64"
            )]
            Some(float) if float.fract() == 0.0 && float.abs() < 1e15 => Value::from(float as i64),
            _ => Value::Number(number),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(normalized).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, normalized(value)))
                .collect(),
        ),
        other => other,
    }
}

/// Decodes the Swift output as `T`, checks it re-encodes to the same JSON, and returns it.
fn round_trip<T: Serialize + DeserializeOwned>(name: &str) -> T {
    let swift = &golden()[name];
    let value: T = serde_json::from_str(swift).unwrap_or_else(|error| panic!("{name}: {error}"));
    let rust = serde_json::to_value(&value).unwrap();
    assert_eq!(
        normalized(rust),
        normalized(serde_json::from_str(swift).unwrap()),
        "{name}"
    );
    value
}

#[test]
fn a_snapshot_reads_as_swift_wrote_it() {
    // When / Then the snapshot round-trips, and reads back as meant
    let snapshot: Snapshot = round_trip("snapshot");
    assert_eq!(snapshot.generation, 7);
    assert_eq!(
        snapshot.taken_at,
        crampet_device::wire::iso8601::parse("2025-12-05T10:20:00Z").unwrap()
    );
    assert_eq!(
        snapshot.root.children[0].traits,
        Traits::ENABLED | Traits::SELECTED
    );
    assert_eq!(snapshot.root.children[1].traits, Traits::NONE);
    assert_eq!(snapshot.system[0].r#ref, ElementRef::new(4));
}

#[test]
fn queries_targets_and_actions_read_as_swift_wrote_them() {
    // When / Then each query, target and action round-trips, and reads back as meant
    let query: ElementQuery = round_trip("query");
    assert_eq!(query.to_string(), r#"type=Button label="Row" index=1"#);
    let targets: Vec<ElementTarget> = round_trip("targets");
    assert!(matches!(
        &targets[1],
        ElementTarget::Element {
            expected_frame: None,
            ..
        }
    ));
    let actions: Vec<ElementAction> = round_trip("actions");
    assert_eq!(
        actions[2],
        ElementAction::LongPress(Duration::from_millis(1500))
    );
    let outcome: ActionOutcome = round_trip("outcome");
    assert_eq!(outcome.method, Method::CoordinateAtResolvedFrame);
}

#[test]
fn alerts_read_as_swift_wrote_them() {
    // When / Then each alert shape round-trips, and reads back as meant
    let actions: Vec<AlertAction> = round_trip("alertActions");
    assert_eq!(actions[2], AlertAction::TapButton("Allow Once".to_owned()));
    let alert: DeviceAlert = round_trip("alert");
    assert_eq!(alert.message, None);
    let interruption: Interruption = round_trip("interruption");
    assert!(interruption.matches(&alert));
}

#[test]
fn devices_read_as_swift_wrote_them() {
    // When / Then each device shape round-trips, and reads back as meant
    let health: UiDriverHealth = round_trip("health");
    assert_eq!(health.uptime, Duration::from_millis(12345));
    let info: DeviceInfo = round_trip("info");
    assert_eq!(info.state, DeviceState::ShuttingDown);
    let spec: DeviceSpec = round_trip("spec");
    assert_eq!(spec.locale.as_str(), "de_DE");
    let _: DeviceSpec = round_trip("specID");
    let settings: DeviceSettings = round_trip("settings");
    assert_eq!(settings, DeviceSettings::standard());
    let _: DeviceSettings = round_trip("settingsPrompts");
}

#[test]
fn logs_and_crashes_read_as_swift_wrote_them() {
    // When / Then each evidence shape round-trips, and reads back as meant
    let _: LogLine = round_trip("log");
    let crash: CrashReport = round_trip("crash");
    assert_eq!(
        crash.file,
        std::path::PathBuf::from("/tmp/Crash Logs/SampleApp-2026.ips")
    );
}

#[test]
fn a_trace_reads_as_swift_wrote_it() {
    // When / Then the trace round-trips, and reads back as meant
    let trace: InteractionTrace = round_trip("trace");
    let kinds: Vec<&Kind> = trace
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::Action(action) => Some(action.kind()),
            _ => None,
        })
        .collect();
    assert_eq!(kinds.len(), 14);
    assert_eq!(
        kinds[11],
        &Kind::WaitFor {
            state: WaitState::Visible,
            text: Some("Done".to_owned()),
            waited: Duration::from_millis(250),
        }
    );
    assert_eq!(
        kinds[4],
        &Kind::Scroll {
            direction: ScrollDirection::Down
        }
    );
    assert_eq!(
        kinds[10],
        &Kind::HandleAlert {
            response: AlertResponse::Tap {
                button: "OK".to_owned()
            }
        }
    );
    let Some(Entry::Action(failed)) = trace.entries().get(13) else {
        panic!("the second wait_for");
    };
    assert_eq!(
        failed.outcome(),
        &Outcome::Failed {
            message: "TARGET_NOT_FOUND: gone".to_owned()
        }
    );
    let Some(Entry::Finish(finish)) = trace.entries().last() else {
        panic!("a finish last");
    };
    assert_eq!(
        finish.assertions[1].check,
        Check::Text {
            equals: "Hi".to_owned()
        }
    );
}

#[test]
fn a_traced_tap_needs_its_target() {
    // When tracing a tap on nothing
    let error = crampet_device::trace::Action::new(UNIX_EPOCH, Kind::Tap, None, Outcome::Changed)
        .unwrap_err();

    // Then it's refused
    assert_eq!(
        error.message,
        "A traced `tap` needs the element it acted on"
    );
}

#[test]
fn dates_are_whole_seconds_with_any_offset() {
    use crampet_device::wire::iso8601;
    // When / Then an offset is applied, a fraction refused on reading and cut on writing
    assert_eq!(
        iso8601::parse("2026-12-05T10:00:00+01:00"),
        iso8601::parse("2026-12-05T09:00:00Z")
    );
    assert_eq!(iso8601::parse("2026-12-05T10:00:00.5Z"), None);
    assert_eq!(
        iso8601::format(UNIX_EPOCH + Duration::from_millis(1_000_750)),
        "1970-01-01T00:16:40Z"
    );
}
