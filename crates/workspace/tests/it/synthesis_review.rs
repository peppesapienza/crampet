//! What the Synthesiser pass changed, by step: the review's cases
//! the fixture doesn't reach.

use crampet_workspace::authoring::{ChangeKind, SynthesisReview};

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
fn a_pruned_step_shows_where_it_was() {
    // Given a draft and the pass's copy without a middle or the last step
    for (name, after, removed) in [
        ("a middle step", &[TAP_A, TAP_C][..], "s2"),
        ("the last step", &[TAP_A, TAP_B], "s3"),
    ] {
        // When they're compared, the name changed too
        let review = SynthesisReview::new(
            &flow("Sign in", &[TAP_A, TAP_B, TAP_C]),
            &flow("Sign in with email", after),
        );

        // Then that one step shows as removed
        assert_eq!(review.flow_fields, ["name"], "{name}");
        let changes: Vec<(&str, &ChangeKind)> = review
            .changes
            .iter()
            .map(|c| (c.id.as_str(), &c.kind))
            .collect();
        assert_eq!(changes, [(removed, &ChangeKind::Removed)], "{name}");
        assert_eq!(review.removed(), 1, "{name}");
        assert!(!review.is_empty(), "{name}");
    }
}

#[test]
fn a_step_made_optional_names_the_field() {
    // Given a step the pass made optional
    let optional = TAP_A.replace("    intent: Tap A", "    intent: Tap A\n    optional: true");

    // When they're compared
    let review = SynthesisReview::new(&flow("Sign in", &[TAP_A]), &flow("Sign in", &[&optional]));

    // Then the change names the field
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
fn an_unchanged_draft_has_an_empty_review() {
    // When a draft is compared with itself
    let review = SynthesisReview::new(&flow("Sign in", &[TAP_A]), &flow("Sign in", &[TAP_A]));

    // Then there's nothing to show
    assert!(review.is_empty());
    assert_eq!(
        review.changes,
        [] as [crampet_workspace::authoring::Change; 0]
    );
}

#[test]
fn text_that_isnt_a_flow_still_diffs_by_line() {
    // When two texts that aren't flows are compared
    let review = SynthesisReview::new("a\nb\n", "a\nc\n");

    // Then there are no step changes but there is a diff
    assert_eq!(
        review.changes,
        [] as [crampet_workspace::authoring::Change; 0]
    );
    assert!(!review.is_empty());
}
