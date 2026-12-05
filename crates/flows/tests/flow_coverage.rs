//! Ported from `FlowCoverageTests`: the assertion-coverage lint (O9), what it warns about, and
//! what it lets be.

use std::collections::BTreeMap;

use crampet_flows::{CoverageWarning, Flow, FlowLibrary, StepId};

fn ids(ids: &[&str]) -> Vec<StepId> {
    ids.iter().map(|id| StepId::from(*id)).collect()
}

#[test]
fn a_flow_that_checks_each_stage_has_no_warnings() {
    let flow = flow(&[
        "tap", "type", "type", "tap", "assert", "tap", "wait", "assert",
    ]);
    assert_eq!(
        flow.coverage_warnings(),
        [] as [crampet_flows::CoverageWarning; 0]
    );
}

#[test]
fn warns_when_nothing_is_asserted_after_the_last_action() {
    let flow = flow(&["tap", "assert", "tap", "scroll", "wait"]);
    let warnings = flow.coverage_warnings();
    assert_eq!(
        warnings,
        [CoverageWarning::NothingAssertedAfter(StepId::from("s3"))]
    );
    assert_eq!(
        warnings[0].to_string(),
        "Nothing is asserted after `s3`, the last action: the flow passes whatever it did"
    );
}

#[test]
fn warns_about_a_run_of_more_actions_than_the_limit_without_an_assertion() {
    let flow = flow(&["tap", "type", "tap", "type", "tap", "tap", "assert"]);
    let warnings = flow.coverage_warnings();
    assert_eq!(
        warnings,
        [CoverageWarning::UnassertedRun(ids(&[
            "s1", "s2", "s3", "s4", "s5", "s6"
        ]))]
    );
    assert_eq!(
        warnings[0].to_string(),
        "`s1` to `s6` are 6 actions with no assertion between them (more than 5)"
    );
}

#[test]
fn counts_only_actions_towards_a_run() {
    // Five actions, with a scroll and a wait between them: not a long run.
    let flow = flow(&[
        "tap", "scroll", "tap", "wait", "tap", "tap", "tap", "assert",
    ]);
    assert_eq!(
        flow.coverage_warnings(),
        [] as [crampet_flows::CoverageWarning; 0]
    );
}

#[test]
fn a_called_flow_checks_for_its_caller() {
    assert_eq!(
        flow(&["tap", "tap", "tap", "call"]).coverage_warnings(),
        [] as [crampet_flows::CoverageWarning; 0]
    );
    assert_eq!(
        flow(&["call", "call"]).coverage_warnings(),
        [] as [crampet_flows::CoverageWarning; 0]
    );
}

#[test]
fn a_long_run_at_the_end_gets_both_warnings() {
    let flow = flow(&["assert", "tap", "tap", "tap", "tap", "tap", "tap"]);
    assert_eq!(
        flow.coverage_warnings(),
        [
            CoverageWarning::UnassertedRun(ids(&["s2", "s3", "s4", "s5", "s6", "s7"])),
            CoverageWarning::NothingAssertedAfter(StepId::from("s7")),
        ]
    );
}

#[test]
fn the_library_warns_with_each_flows_file() {
    let library = FlowLibrary::from_files(&BTreeMap::from([
        ("weak.flow.yaml".to_owned(), yaml(&["tap"], "weak")),
        (
            "strong.flow.yaml".to_owned(),
            yaml(&["tap", "assert"], "strong"),
        ),
    ]))
    .unwrap();
    let warnings = library.warnings();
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
