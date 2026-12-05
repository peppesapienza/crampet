//! Ported from `FlowDiffTests`.

mod support;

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
fn is_empty_for_the_same_flow() {
    let diff = FlowDiff::between(&sign_in(), &sign_in(), CONTEXT);
    assert!(diff.is_empty());
    assert_eq!(diff.unified("a.flow.yaml"), "");
}

/// A selector heal changes one line of the canonical text.
#[test]
fn shows_a_changed_selector_as_one_line() {
    let base = sign_in();
    let patched = FlowPatch::new(vec![Operation::Replace(
        Pointer::step("s4", &["tapOn", "selector"]),
        mapping([("id", string("signIn.continue"))]),
    )])
    .applied(&base)
    .unwrap();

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
fn counts_added_lines_at_the_end() {
    let base = sign_in();
    let patched = FlowPatch::new(vec![Operation::Add(
        Pointer::parse("/steps/-").unwrap(),
        mapping([
            ("id", string("s7")),
            ("intent", string("Sign out")),
            (
                "tapOn",
                mapping([("selector", mapping([("id", string("settings.signOut"))]))]),
            ),
        ]),
    )])
    .applied(&base)
    .unwrap();
    let diff = FlowDiff::between(&base, &patched, 1);

    assert_eq!(diff.hunks.len(), 1);
    assert_eq!(
        diff.unified("f.flow.yaml"),
        r#"--- a/f.flow.yaml
+++ b/f.flow.yaml
@@ -40,1 +40,5 @@
     locked: true
+  - id: s7
+    intent: Sign out
+    tapOn:
+      selector: { id: "settings.signOut" }
"#
    );
}

/// Changes further apart than twice the context are separate hunks; closer ones share one.
#[test]
fn splits_distant_changes_into_hunks() {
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

    let apart = FlowDiff::between(&base, &patched, CONTEXT);
    let starts: Vec<usize> = apart.hunks.iter().map(|hunk| hunk.base_start).collect();
    assert_eq!(starts, [9, 34]);
    let base_counts: Vec<usize> = apart.hunks.iter().map(Hunk::base_count).collect();
    assert_eq!(base_counts, [7, 7]);
    let patched_counts: Vec<usize> = apart.hunks.iter().map(Hunk::patched_count).collect();
    assert_eq!(patched_counts, [7, 7]);
    assert_eq!(FlowDiff::between(&base, &patched, 13).hunks.len(), 1);
}

#[test]
fn shows_a_removed_step_against_the_base_text() {
    let base = sign_in().yaml();
    let patched = FlowPatch::new(vec![Operation::Remove(Pointer::step("s5", &[]))])
        .applied(&Flow::parse(&base, None).unwrap())
        .unwrap();
    let diff = FlowDiff::of_texts(&base, &patched.yaml(), 0);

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
