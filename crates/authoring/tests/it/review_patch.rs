//! What the Synthesiser pass may change on a draft, and what it
//! may not (boundary 6).

use crampet_authoring::ReviewPatch;
use crampet_authoring::review_patch::Violation;
use crampet_flows::{
    Action, ElementSelector, Flow, FlowPatch, SelectorKeys, StepId, Template, TextMatch,
};
use crampet_primitives::error::Code;

/// A draft with one step of each kind a review meets: s0 runs a reused flow, s1 taps with a
/// fallback, s3 has the Synthesizer's note, s4 is locked, s6 and s7 are assertions.
const DRAFT: &str = r#"crampet: 0
id: shop.checkout
name: Checkout
intent: Buy the first product
tags: [shop]
steps:
  - id: s0
    intent: Run auth.sign-in
    runFlow:
      ref: auth.sign-in
  - id: s1
    intent: Tap “First product”
    tapOn:
      selector: { id: "products.first" }
      fallbacks: [{ role: button, label: "First product" }]
  - id: s2
    intent: Enter the coupon code
    inputText:
      selector: { id: "checkout.coupon" }
      text: "SAVE10"
  - id: s3
    intent: Bring the pay button into view
    scrollUntilVisible:
      selector: { id: "checkout.pay" }
    note: "Scrolled 3 times"
  - id: s4
    intent: Pay
    tapOn:
      selector: { id: "checkout.pay" }
    locked: true
  - id: s5
    intent: Wait for the receipt
    waitFor:
      selector: { id: "order.receipt" }
    timeoutMs: 20000
  - id: s6
    intent: The order is confirmed
    assertVisible:
      selector: { id: "order.confirmed" }
  - id: s7
    intent: The confirmation names the order
    assertText:
      selector: { id: "order.title" }
      equals: "Order 1"
"#;

/// One JSON Patch operation; `value` is JSON text.
fn op(name: &str, path: &str, value: Option<&str>) -> String {
    let value = value.map_or_else(String::new, |value| format!(", \"value\": {value}"));
    format!("{{ \"op\": \"{name}\", \"path\": \"{path}\"{value} }}")
}

fn add(path: &str, value: &str) -> String {
    op("add", path, Some(value))
}

fn replace(path: &str, value: &str) -> String {
    op("replace", path, Some(value))
}

fn remove(path: &str) -> String {
    op("remove", path, None)
}

fn moving(from: &str, to: &str) -> String {
    format!("{{ \"op\": \"move\", \"from\": \"{from}\", \"path\": \"{to}\" }}")
}

/// `operations`, each a JSON Patch operation, checked against `flow`.
fn review_on(operations: &[String], flow: &str) -> Result<ReviewPatch, Violation> {
    // The test's own draft or patch must read.
    let patch: FlowPatch = serde_json::from_str(&format!("[{}]", operations.join(","))).unwrap();
    ReviewPatch::new(patch, &Flow::parse(flow, None).unwrap())
}

fn review(operations: &[String]) -> ReviewPatch {
    review_on(operations, DRAFT).unwrap()
}

fn violation_on(operations: &[String], flow: &str) -> Violation {
    match review_on(operations, flow) {
        Ok(reviewed) => panic!("Expected a violation, got {}", reviewed.reviewed.yaml()),
        Err(violation) => violation,
    }
}

fn violation(operations: &[String]) -> Violation {
    violation_on(operations, DRAFT)
}

fn id(raw: &str) -> StepId {
    StepId::from(raw)
}

fn ids(reviewed: &ReviewPatch) -> Vec<&str> {
    reviewed
        .reviewed
        .steps
        .iter()
        .map(|step| step.id.as_str())
        .collect()
}

const NEW_ASSERTION: &str = r#"{ "id": "a1", "intent": "The total shows", "assertVisible": { "selector": { "id": "order.total" } } }"#;

const NEGATIVE_CHECK: &str = r#"{ "id": "a1", "intent": "No error shows", "assertNotVisible": { "selector": { "id": "checkout.error" } } }"#;

// What a review may change

#[test]
fn a_review_may_reword_the_flow_and_flag_an_action_optional() {
    // Given new names, intents, notes and an optional flag
    let patch = [
        replace("/name", r#""Check out the first product""#),
        replace("/intent", r#""Buy the first product and see it confirmed""#),
        replace("/steps/{id=s1}/intent", r#""Open the first product""#),
        add("/steps/{id=s2}/note", r#""The coupon is the test store's""#),
        add("/steps/{id=s3}/optional", "true"),
        replace("/steps/{id=s6}/intent", r#""The order shows as confirmed""#),
        add("/steps/{id=s7}/note", r#""The fixture's first order""#),
    ];

    // When reviewing
    let reviewed = review(&patch).reviewed;

    // Then they're applied
    assert_eq!(reviewed.name, "Check out the first product");
    assert_eq!(
        reviewed.step("s1").unwrap().intent,
        "Open the first product"
    );
    assert_eq!(
        reviewed.step("s6").unwrap().intent,
        "The order shows as confirmed"
    );
    assert_eq!(
        reviewed.step("s7").unwrap().note.as_deref(),
        Some("The fixture's first order")
    );
    assert!(reviewed.step("s3").unwrap().is_optional);
}

#[test]
fn a_review_may_swap_or_drop_an_actions_selectors() {
    let by_id = ElementSelector::new(SelectorKeys {
        identifier: Some(TextMatch::Equals(Template::new("products.first").unwrap())),
        ..SelectorKeys::default()
    })
    .unwrap();
    for (name, patch, fallbacks) in [
        (
            "swapped",
            vec![
                replace(
                    "/steps/{id=s1}/tapOn/selector",
                    r#"{ "role": "button", "label": "First product" }"#,
                ),
                replace(
                    "/steps/{id=s1}/tapOn/fallbacks",
                    r#"[{ "id": "products.first" }]"#,
                ),
            ],
            vec![by_id],
        ),
        (
            "dropped",
            vec![remove("/steps/{id=s1}/tapOn/fallbacks")],
            vec![],
        ),
    ] {
        // When reviewing
        let reviewed = review(&patch).reviewed;

        // Then the step still taps, with these fallbacks
        let Action::TapOn(target) = &reviewed.step("s1").unwrap().action else {
            panic!("{name}: s1 should still tap");
        };
        assert_eq!(target.fallbacks, fallbacks, "{name}");
    }
}

#[test]
fn a_review_may_add_assertions() {
    // Given one appended and one before s6
    let patch = [
        add("/steps/-", NEW_ASSERTION),
        add(
            "/steps/{id=s6}",
            r#"{ "id": "a2", "intent": "The spinner is gone", "assertNotVisible": { "selector": { "id": "checkout.spinner" } } }"#,
        ),
    ];

    // When reviewing
    let reviewed = review(&patch);

    // Then both are in place
    assert_eq!(
        ids(&reviewed),
        ["s0", "s1", "s2", "s3", "s4", "s5", "a2", "s6", "s7", "a1"]
    );
}

#[test]
fn a_review_may_prune_a_detour() {
    for (name, patch, left) in [
        (
            "nothing to change",
            vec![],
            &["s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7"][..],
        ),
        (
            "two actions",
            vec![remove("/steps/{id=s2}"), remove("/steps/{id=s3}")],
            &["s0", "s1", "s4", "s5", "s6", "s7"],
        ),
        (
            "an action after the last negative check",
            vec![
                add("/steps/{id=s1}", NEGATIVE_CHECK),
                remove("/steps/{id=s2}"),
            ],
            &["s0", "a1", "s1", "s3", "s4", "s5", "s6", "s7"],
        ),
    ] {
        // When reviewing
        let reviewed = review(&patch);

        // Then these steps are left
        assert_eq!(ids(&reviewed), left, "{name}");
    }
}

/// Checks that each patch of `DRAFT` is refused for its reason.
fn refused(rows: impl IntoIterator<Item = (&'static str, Vec<String>, Violation)>) {
    for (name, patch, expected) in rows {
        assert_eq!(violation(&patch), expected, "{name}");
    }
}

// Selectors and notes stay the draft's

#[test]
fn a_review_may_not_invent_a_selector_or_change_the_drafts_note() {
    // When / Then each is refused
    refused([
        (
            "a new selector",
            vec![replace(
                "/steps/{id=s1}/tapOn/selector",
                r#"{ "label": "Buy now" }"#,
            )],
            Violation::AddsSelector(id("s1")),
        ),
        (
            "a new fallback",
            vec![add(
                "/steps/{id=s2}/inputText/fallbacks",
                r#"[{ "label": "Coupon" }]"#,
            )],
            Violation::AddsSelector(id("s2")),
        ),
        (
            "a new wait target",
            vec![replace(
                "/steps/{id=s5}/waitFor/selector",
                r#"{ "id": "checkout.progress" }"#,
            )],
            Violation::ChangesStep(id("s5"), "waitFor".to_owned()),
        ),
        (
            "a reworded note",
            vec![replace("/steps/{id=s3}/note", r#""Scrolls to Pay""#)],
            Violation::ChangesNote(id("s3")),
        ),
        (
            "a removed note",
            vec![remove("/steps/{id=s3}/note")],
            Violation::ChangesNote(id("s3")),
        ),
    ]);
}

// Assertions and locked steps stay (boundary 6)

#[test]
fn a_review_may_not_drop_retarget_or_loosen_an_assertion() {
    let asserts = |step, field: &str| Violation::ChangesAssertion(id(step), field.to_owned());
    // Same id, so it reads as the same step changed, not as one removed.
    let replacement = r#"{ "id": "s6", "intent": "The order is confirmed", "waitFor": { "selector": { "id": "order.confirmed" } } }"#;

    // When / Then each is refused
    refused([
        (
            "removing assertVisible",
            vec![remove("/steps/{id=s6}")],
            Violation::RemovesStep(id("s6")),
        ),
        (
            "removing assertText",
            vec![remove("/steps/{id=s7}")],
            Violation::RemovesStep(id("s7")),
        ),
        (
            "removing them with the actions",
            vec![
                remove("/steps/{id=s1}"),
                remove("/steps/{id=s6}"),
                remove("/steps/{id=s7}"),
            ],
            Violation::RemovesStep(id("s6")),
        ),
        (
            "replacing it with another step",
            vec![replace("/steps/{id=s6}", replacement)],
            asserts("s6", "assertVisible"),
        ),
        (
            "equals loosened to contains",
            vec![
                remove("/steps/{id=s7}/assertText/equals"),
                add("/steps/{id=s7}/assertText/contains", r#""Order""#),
            ],
            asserts("s7", "assertText"),
        ),
        (
            "retargeted",
            vec![replace(
                "/steps/{id=s6}/assertVisible/selector",
                r#"{ "id": "app.root" }"#,
            )],
            asserts("s6", "assertVisible"),
        ),
        (
            "turned into its opposite",
            vec![moving(
                "/steps/{id=s6}/assertVisible",
                "/steps/{id=s6}/assertNotVisible",
            )],
            asserts("s6", "assertVisible"),
        ),
        (
            "given more time",
            vec![add("/steps/{id=s6}/timeoutMs", "60000")],
            asserts("s6", "timeoutMs"),
        ),
    ]);
}

#[test]
fn a_review_may_not_touch_add_or_make_a_locked_step() {
    let locked = r#"{ "id": "a1", "intent": "The total shows", "assertVisible": { "selector": { "id": "order.total" } }, "locked": true }"#;

    // When / Then each is refused
    refused([
        (
            "rewording one",
            vec![replace("/steps/{id=s4}/intent", r#""Pay for the order""#)],
            Violation::ChangesLockedStep(id("s4")),
        ),
        (
            "removing one",
            vec![remove("/steps/{id=s4}")],
            Violation::RemovesStep(id("s4")),
        ),
        (
            "locking a step",
            vec![add("/steps/{id=s1}/locked", "true")],
            Violation::ChangesStep(id("s1"), "locked".to_owned()),
        ),
        (
            "adding a locked one",
            vec![add("/steps/-", locked)],
            Violation::AddsLockedStep(id("a1")),
        ),
    ]);
}

// Actions stay as recorded

#[test]
fn a_review_may_not_change_what_the_journey_does() {
    let tap = r#"{ "id": "x1", "intent": "Tap Done", "tapOn": { "selector": { "id": "done" } } }"#;
    let reused = r#"{ "id": "s2", "intent": "The coupon applies", "assertVisible": { "selector": { "id": "checkout.discount" } } }"#;
    let changes = |step, field: &str| Violation::ChangesStep(id(step), field.to_owned());

    // When / Then each is refused
    refused([
        (
            "removing a reused flow",
            vec![remove("/steps/{id=s0}")],
            Violation::RemovesStep(id("s0")),
        ),
        (
            "adding an action",
            vec![add("/steps/-", tap)],
            Violation::AddsAction(id("x1"), "tapOn".to_owned()),
        ),
        (
            "typing other text",
            vec![replace("/steps/{id=s2}/inputText/text", r#""FREE100""#)],
            changes("s2", "inputText"),
        ),
        (
            "scrolling another way",
            vec![add(
                "/steps/{id=s3}/scrollUntilVisible/direction",
                r#""up""#,
            )],
            changes("s3", "scrollUntilVisible"),
        ),
        (
            "waiting for the opposite",
            vec![add("/steps/{id=s5}/waitFor/state", r#""absent""#)],
            changes("s5", "waitFor"),
        ),
        (
            "waiting less",
            vec![replace("/steps/{id=s5}/timeoutMs", "1000")],
            changes("s5", "timeoutMs"),
        ),
        (
            "reordering",
            vec![moving("/steps/{id=s2}", "/steps/{id=s1}")],
            Violation::ReordersSteps,
        ),
        (
            "reordering after pruning",
            vec![
                remove("/steps/{id=s2}"),
                moving("/steps/{id=s3}", "/steps/{id=s1}"),
            ],
            Violation::ReordersSteps,
        ),
        (
            "reusing a removed id",
            vec![remove("/steps/{id=s2}"), add("/steps/-", reused)],
            Violation::ReusesId(id("s2")),
        ),
        (
            "changing the flow's id",
            vec![replace("/id", r#""shop.buy""#)],
            Violation::ChangesFlow("id".to_owned()),
        ),
        (
            "removing its tags",
            vec![remove("/tags")],
            Violation::ChangesFlow("tags".to_owned()),
        ),
    ]);
}

#[test]
fn a_review_may_not_remove_what_shapes_the_next_steps() {
    // Given a relaunch, an alert answer and a wait
    let flow = r#"crampet: 0
id: shop.relaunch
name: Relaunch
intent: Relaunch and allow notifications
steps:
  - id: s1
    intent: Relaunch the app
    launchApp: {}
  - id: s2
    intent: Allow notifications
    handleAlert:
      action: accept
  - id: s3
    intent: Wait for home
    waitFor:
      selector: { id: "home.title" }
  - id: s4
    intent: Home shows
    assertVisible:
      selector: { id: "home.title" }
"#;
    for step in ["s1", "s2", "s3"] {
        // When / Then removing one is refused
        assert_eq!(
            violation_on(&[remove(&format!("/steps/{{id={step}}}"))], flow),
            Violation::RemovesStep(id(step))
        );
    }
}

// Negative checks keep their actions

#[test]
fn an_action_before_a_negative_check_may_not_be_pruned_or_made_optional() {
    let weakens = |step| Violation::WeakensNegativeCheck {
        step: id(step),
        check: id("a1"),
    };

    // When / Then each is refused
    refused([
        (
            "pruned",
            vec![remove("/steps/{id=s2}"), add("/steps/-", NEGATIVE_CHECK)],
            weakens("s2"),
        ),
        (
            "optional",
            vec![
                add("/steps/{id=s3}/optional", "true"),
                add("/steps/-", NEGATIVE_CHECK),
            ],
            weakens("s3"),
        ),
    ]);
}

#[test]
fn a_wait_for_absent_is_a_negative_check() {
    // Given a wait for a spinner to go
    let flow = r#"crampet: 0
id: shop.pay
name: Pay
intent: Pay and wait for the spinner to go
steps:
  - id: s1
    intent: Pay
    tapOn:
      selector: { id: "checkout.pay" }
  - id: s2
    intent: Wait for the payment to finish
    waitFor:
      selector: { id: "checkout.spinner" }
      state: absent
  - id: s3
    intent: The order is confirmed
    assertVisible:
      selector: { id: "order.confirmed" }
"#;

    // When / Then the action before it can't be pruned
    assert_eq!(
        violation_on(&[remove("/steps/{id=s1}")], flow),
        Violation::WeakensNegativeCheck {
            step: id("s1"),
            check: id("s2")
        }
    );
}

#[test]
fn a_patch_that_does_not_apply_is_refused() {
    // When removing a step that isn't there
    let violation = violation(&[remove("/steps/{id=s9}")]);

    // Then the patch's error is kept
    let Violation::DoesNotApply(error) = violation else {
        panic!("Expected DoesNotApply");
    };
    assert_eq!(error.code, Code::FlowInvalid);
}
