//! The assertion-coverage lint (O9): what it warns about, and what it lets be.

use std::collections::BTreeMap;

use crampet_flows::{CoverageWarning, Flow, FlowLibrary, StepId};

fn ids(ids: &[&str]) -> Vec<StepId> {
    ids.iter().map(|id| StepId::from(*id)).collect()
}

#[test]
fn a_flow_that_checks_what_it_does_has_no_warnings() {
    // Given flows that assert often enough
    let cases: [(&str, &[&str]); 4] = [
        (
            "checks each stage",
            &[
                "tap", "type", "type", "tap", "assert", "tap", "wait", "assert",
            ],
        ),
        (
            "scrolls and waits aren't actions",
            &[
                "tap", "scroll", "tap", "wait", "tap", "tap", "tap", "assert",
            ],
        ),
        (
            "a called flow checks for its caller",
            &["tap", "tap", "tap", "call"],
        ),
        ("only calls", &["call", "call"]),
    ];
    for (name, kinds) in cases {
        // When linted
        let warnings = flow(kinds).coverage_warnings();

        // Then nothing is said
        assert_eq!(warnings, [], "{name}");
    }
}

#[test]
fn unasserted_actions_are_warned_about() {
    // Given flows that leave actions unchecked
    let after = |step: &str| CoverageWarning::NothingAssertedAfter(StepId::from(step));
    let cases: [(&str, &[&str], Vec<CoverageWarning>); 3] = [
        (
            "nothing after the last action",
            &["tap", "assert", "tap", "scroll", "wait"],
            vec![after("s3")],
        ),
        (
            "a run over the limit",
            &["tap", "type", "tap", "type", "tap", "tap", "assert"],
            vec![CoverageWarning::UnassertedRun(ids(&[
                "s1", "s2", "s3", "s4", "s5", "s6",
            ]))],
        ),
        (
            "a long run at the end",
            &["assert", "tap", "tap", "tap", "tap", "tap", "tap"],
            vec![
                CoverageWarning::UnassertedRun(ids(&["s2", "s3", "s4", "s5", "s6", "s7"])),
                after("s7"),
            ],
        ),
    ];
    for (name, kinds, expected) in cases {
        // When linted
        let warnings = flow(kinds).coverage_warnings();

        // Then each gap is named
        assert_eq!(warnings, expected, "{name}");
    }
}

#[test]
fn the_library_warns_with_the_flows_file() {
    // Given one flow that asserts and one that doesn't
    let library = FlowLibrary::from_files(&BTreeMap::from([
        ("weak.flow.yaml".to_owned(), yaml(&["tap"], "weak")),
        (
            "strong.flow.yaml".to_owned(),
            yaml(&["tap", "assert"], "strong"),
        ),
    ]))
    .unwrap();

    // When the library is linted
    let warnings = library.warnings();

    // Then only the weak one is named, with its file
    let flow_ids: Vec<&str> = warnings.iter().map(|w| w.flow_id.as_str()).collect();
    assert_eq!(flow_ids, ["weak"]);
    let descriptions: Vec<String> = warnings.iter().map(ToString::to_string).collect();
    assert_eq!(
        descriptions,
        [
            "weak.flow.yaml: Nothing is asserted after `s1`, the last action: the flow passes \
          whatever it did"
        ]
    );
}

/// A flow whose steps `s1`, `s2`… are these kinds of step.
fn flow(kinds: &[&str]) -> Flow {
    Flow::parse(&yaml(kinds, "app.journey"), None).unwrap()
}

fn yaml(kinds: &[&str], id: &str) -> String {
    let mut lines = vec![
        "crampet: 0".to_owned(),
        format!("id: {id}"),
        "name: Journey".to_owned(),
        "intent: Go somewhere".to_owned(),
        "steps:".to_owned(),
    ];
    for (index, kind) in kinds.iter().enumerate() {
        let action = match *kind {
            "tap" => r#"tapOn: { selector: { id: "button" } }"#,
            "type" => r#"inputText: { selector: { id: "field" }, text: "hi" }"#,
            "assert" => r#"assertVisible: { selector: { id: "title" } }"#,
            "wait" => r#"waitFor: { selector: { id: "title" } }"#,
            "scroll" => r#"scrollUntilVisible: { selector: { id: "row" } }"#,
            "call" => "runFlow: { ref: app.other }",
            other => panic!("unknown kind {other}"),
        };
        lines.push(format!("  - id: s{}", index + 1));
        lines.push(format!("    intent: Step {}", index + 1));
        lines.push(format!("    {action}"));
    }
    lines.join("\n") + "\n"
}
