//! Synthesis against the Swift build's own drafts. Each case in `golden/` was written once by the
//! Swift build: a trace (`<name>.trace.json`, as a session folder's `trace.json` has it), its
//! header, plan and variables (`cases.json`), and what Swift's `Synthesizer` made of it,
//! `<name>.flow.yaml` or `<name>.error`. No recorded session in fixtures/recordings/sessions keeps
//! a trace, so the cases are built there.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crampet_authoring::Plan;
use crampet_authoring::synthesizer::{Header, Synthesizer};
use crampet_device::InteractionTrace;
use crampet_flows::{AppLaunch, Template};
use crampet_primitives::FlowId;
use serde_json::Value;

fn golden() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(golden().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap().to_owned())
        .collect()
}

/// Swift writes a whole `Double` as an integer (`100`), `serde_json` as `100.0`.
fn whole_floats_as_integers(value: Value) -> Value {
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
        Value::Array(items) => {
            Value::Array(items.into_iter().map(whole_floats_as_integers).collect())
        }
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, field)| (key, whole_floats_as_integers(field)))
                .collect(),
        ),
        other => other,
    }
}

#[test]
fn synthesizes_every_case_as_swift_does() {
    // Given the cases Swift drafted
    let cases: Vec<Value> = serde_json::from_str(&read("cases.json")).unwrap();
    assert_eq!(cases.len(), 9);
    for case in &cases {
        // Given a recorded trace
        let name = case["name"].as_str().unwrap();
        let text = read(&format!("{name}.trace.json"));
        let trace: InteractionTrace = serde_json::from_str(&text).unwrap();
        // Every field of Swift's trace survives the round trip.
        assert_eq!(
            whole_floats_as_integers(serde_json::to_value(&trace).unwrap()),
            serde_json::from_str::<Value>(&text).unwrap(),
            "{name}: the trace"
        );

        let launch = case["launchArguments"].as_array().map(|arguments| {
            AppLaunch::new(
                case["clearState"].as_bool().unwrap(),
                arguments
                    .iter()
                    .map(|argument| Template::literal(argument.as_str().unwrap()))
                    .collect(),
                BTreeMap::new(),
            )
            .unwrap()
        });
        let header = Header {
            id: FlowId::new(case["id"].as_str().unwrap()),
            name: case["title"].as_str().unwrap().to_owned(),
            intent: case["intent"].as_str().unwrap().to_owned(),
            launch,
        };
        let plan = Plan::with(
            strings(&case["intents"]),
            strings(&case["reusedFlows"])
                .into_iter()
                .map(FlowId::new)
                .collect(),
            strings(&case["vars"]),
            strings(&case["secrets"]),
            Vec::new(),
        )
        .unwrap();
        let variables: HashMap<String, String> =
            serde_json::from_value(case["variables"].clone()).unwrap();
        let synthesizer = Synthesizer {
            default_timeout: Duration::from_millis(case["defaultTimeoutMs"].as_u64().unwrap()),
        };

        // When drafting
        let drafted = synthesizer.draft(&header, &plan, &trace, &variables);
        // Then it's Swift's flow, or its error
        let expected_flow = golden().join(format!("{name}.flow.yaml"));
        if expected_flow.exists() {
            let flow = drafted.unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(flow.yaml(), read(&format!("{name}.flow.yaml")), "{name}");
        } else {
            let error = drafted.expect_err(name);
            assert_eq!(
                format!("{}: {}\n", error.code, error.message),
                read(&format!("{name}.error")),
                "{name}"
            );
        }
    }
}
