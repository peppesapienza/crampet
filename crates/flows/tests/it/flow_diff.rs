//! `FlowDiff` over the fixture flow.

use crate::support;

use crampet_flows::{Flow, FlowDiff, FlowPatch, Hunk, Line, Operation, Pointer};
use crampet_yaml::Value;
use support::sign_in;

fn string(text: &str) -> Value {
    Value::String(text.to_owned())
}

fn mapping<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    Value::Mapping(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

const CONTEXT: usize = FlowDiff::DEFAULT_CONTEXT;

#[test]
fn a_flow_has_no_diff_with_itself() {
    // When a flow is diffed with itself
    let diff = FlowDiff::between(&sign_in(), &sign_in(), CONTEXT);

    // Then there's nothing to show
    assert!(diff.is_empty());
    assert_eq!(diff.unified("a.flow.yaml"), "");
}

#[test]
fn a_changed_selector_is_a_one_line_diff() {
    // Given a healed selector
    let base = sign_in();
    let patched = FlowPatch::new(vec![Operation::Replace(
        Pointer::step("s4", &["tapOn", "selector"]),
        mapping([("id", string("signIn.continue"))]),
    )])
    .applied(&base)
    .unwrap();

    // When / Then one line of the canonical text changes
    assert_eq!(
        FlowDiff::between(&base, &patched, CONTEXT)
            .unified(".crampet/flows/auth/sign-in-open-settings.flow.yaml"),
        r#"--- a/.crampet/flows/auth/sign-in-open-settings.flow.yaml
+++ b/.crampet/flows/auth/sign-in-open-settings.flow.yaml
@@ -26,7 +26,7 @@
   - id: s4
     intent: Submit the sign-in form
     tapOn:
-      selector: { role: button, label: "Continue" }
+      selector: { id: "signIn.continue" }
     note: "Grade B: the Continue button has no accessibilityIdentifier yet"
   - id: s5
     intent: Open the Settings tab
"#
    );
}

#[test]
fn changes_further_apart_than_twice_the_context_are_separate_hunks() {
    // Given a change near each end of the flow
    let base = sign_in();
    let patched = FlowPatch::new(vec![
        Operation::Replace(Pointer::step("s1", &["intent"]), string("Open sign-in")),
        Operation::Replace(
            Pointer::step("s6", &["intent"]),
            string("Settings is shown"),
        ),
    ])
    .applied(&base)
    .unwrap();

    // When they're diffed
    let apart = FlowDiff::between(&base, &patched, CONTEXT);

    // Then there are two hunks
    let starts: Vec<usize> = apart.hunks.iter().map(|hunk| hunk.base_start).collect();
    assert_eq!(starts, [9, 34]);
    let base_counts: Vec<usize> = apart.hunks.iter().map(Hunk::base_count).collect();
    assert_eq!(base_counts, [7, 7]);
    let patched_counts: Vec<usize> = apart.hunks.iter().map(Hunk::patched_count).collect();
    assert_eq!(patched_counts, [7, 7]);

    // And one when the context bridges them
    assert_eq!(FlowDiff::between(&base, &patched, 13).hunks.len(), 1);
}

#[test]
fn a_removed_step_is_shown_against_the_base_text() {
    // Given a flow without its fifth step
    let base = sign_in().yaml();
    let patched = FlowPatch::new(vec![Operation::Remove(Pointer::step("s5", &[]))])
        .applied(&Flow::parse(&base, None).unwrap())
        .unwrap();

    // When diffed with no context
    let diff = FlowDiff::of_texts(&base, &patched.yaml(), 0);

    // Then the hunk only removes, and adds nothing
    let removed = |text: &str| Line::Removed(text.to_owned());
    assert_eq!(
        diff.hunks,
        [Hunk {
            base_start: 31,
            patched_start: 31,
            lines: vec![
                removed("  - id: s5"),
                removed("    intent: Open the Settings tab"),
                removed("    tapOn:"),
                removed(r#"      selector: { role: tab, label: "Settings" }"#),
                removed(
                    r#"    note: "A tab-bar item's identifier is its SF Symbol's name (gear); tab.settings is on the tab's content""#
                ),
            ],
        }]
    );
    assert!(diff.unified("f").contains("@@ -31,5 +30,0 @@"));
}
