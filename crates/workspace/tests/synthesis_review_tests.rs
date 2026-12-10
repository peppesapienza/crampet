//! `SynthesisReviewTests.swift`: what the Synthesiser pass changed, by step: the review's cases
//! the fixture doesn't reach.

use crampet_workspace::authoring::{Change, ChangeKind, SynthesisReview};

fn flow(name: &str, steps: &[&str]) -> String {
    format!(
        "crampet: 0\nid: auth.sign-in\nname: {name}\nintent: Sign in\nsteps:\n{}",
        steps.join("\n")
    )
}

const TAP_A: &str = "  - id: s1\n    intent: Tap A\n    tapOn:\n      selector: { id: \"a\" }";
const TAP_B: &str = "  - id: s2\n    intent: Tap B\n    tapOn:\n      selector: { id: \"b\" }";
const TAP_C: &str = "  - id: s3\n    intent: Tap C\n    tapOn:\n      selector: { id: \"c\" }";

#[test]
fn a_pruned_detour_shows_where_it_was() {
    let review = SynthesisReview::new(
        &flow("Sign in", &[TAP_A, TAP_B, TAP_C]),
        &flow("Sign in with email", &[TAP_A, TAP_C]),
    );
    assert_eq!(review.flow_fields, ["name"]);
    assert_eq!(
        review.changes,
        [Change {
            id: "s2".to_owned(),
            kind: ChangeKind::Removed,
            intent: "Tap B".to_owned(),
            was: None,
            action: "tapOn".to_owned(),
        }]
    );
    assert_eq!(review.removed(), 1);
    assert!(!review.is_empty());
}

#[test]
fn the_last_step_removed_comes_last() {
    let review = SynthesisReview::new(
        &flow("Sign in", &[TAP_A, TAP_B]),
        &flow("Sign in", &[TAP_A]),
    );
    let ids: Vec<&str> = review.changes.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["s2"]);
}

#[test]
fn a_step_made_optional_names_the_field() {
    let optional = TAP_A.replace("    intent: Tap A", "    intent: Tap A\n    optional: true");
    let review = SynthesisReview::new(&flow("Sign in", &[TAP_A]), &flow("Sign in", &[&optional]));
    let kinds: Vec<&ChangeKind> = review.changes.iter().map(|c| &c.kind).collect();
    assert_eq!(
        kinds,
        [&ChangeKind::Changed {
            fields: vec!["optional".to_owned()]
        }]
    );
    assert_eq!(review.changes[0].was, None);
}

#[test]
fn an_unchanged_draft_is_empty() {
    let review = SynthesisReview::new(&flow("Sign in", &[TAP_A]), &flow("Sign in", &[TAP_A]));
    assert!(review.is_empty());
    assert_eq!(
        review.changes,
        [] as [crampet_workspace::authoring::Change; 0]
    );
}

#[test]
fn text_that_isnt_a_flow_still_diffs_by_line() {
    let review = SynthesisReview::new("a\nb\n", "a\nc\n");
    assert_eq!(
        review.changes,
        [] as [crampet_workspace::authoring::Change; 0]
    );
    assert!(!review.is_empty());
}
