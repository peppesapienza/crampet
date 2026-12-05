//! Ported from `ReviewPatchTests`: what the Synthesiser pass may change on a draft, and what it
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
fn an_empty_patch_keeps_the_draft() {
    let reviewed = review(&[]);
    assert_eq!(reviewed.reviewed, reviewed.draft);
}

#[test]
fn rewords_the_flow_and_its_steps() {
    let reviewed = review(&[
        replace("/name", r#""Check out the first product""#),
        replace("/intent", r#""Buy the first product and see it confirmed""#),
        replace("/steps/{id=s1}/intent", r#""Open the first product""#),
        add("/steps/{id=s2}/note", r#""The coupon is the test store's""#),
        replace("/steps/{id=s6}/intent", r#""The order shows as confirmed""#),
        add("/steps/{id=s7}/note", r#""The fixture's first order""#),
    ]);
    assert_eq!(reviewed.reviewed.name, "Check out the first product");
    assert_eq!(
        reviewed.reviewed.step("s1").unwrap().intent,
        "Open the first product"
    );
    assert_eq!(
        reviewed.reviewed.step("s6").unwrap().intent,
        "The order shows as confirmed"
    );
    assert_eq!(
        reviewed.reviewed.step("s7").unwrap().note.as_deref(),
        Some("The fixture's first order")
    );
}

#[test]
fn flags_an_action_optional() {
    let reviewed = review(&[add("/steps/{id=s3}/optional", "true")]);
    assert!(reviewed.reviewed.step("s3").unwrap().is_optional);
}

#[test]
fn changes_an_actions_selectors() {
    let reviewed = review(&[
        replace(
            "/steps/{id=s1}/tapOn/selector",
            r#"{ "role": "button", "label": "First product" }"#,
        ),
        replace(
            "/steps/{id=s1}/tapOn/fallbacks",
            r#"[{ "id": "products.first" }]"#,
        ),
    ]);
    let Action::TapOn(target) = &reviewed.reviewed.step("s1").unwrap().action else {
        panic!("s1 should still tap");
    };
    assert_eq!(
        target.fallbacks,
        [ElementSelector::new(SelectorKeys {
            identifier: Some(TextMatch::Equals(Template::new("products.first").unwrap())),
            ..SelectorKeys::default()
        })
        .unwrap()]
    );
}

#[test]
fn adds_assertions() {
    let reviewed = review(&[
        add("/steps/-", NEW_ASSERTION),
        add(
            "/steps/{id=s6}",
            r#"{ "id": "a2", "intent": "The spinner is gone", "assertNotVisible": { "selector": { "id": "checkout.spinner" } } }"#,
        ),
    ]);
    assert_eq!(
        ids(&reviewed),
        ["s0", "s1", "s2", "s3", "s4", "s5", "a2", "s6", "s7", "a1"]
    );
}

#[test]
fn drops_a_fallback() {
    let reviewed = review(&[remove("/steps/{id=s1}/tapOn/fallbacks")]);
    let Action::TapOn(target) = &reviewed.reviewed.step("s1").unwrap().action else {
        panic!("s1 should still tap");
    };
    assert_eq!(target.fallbacks, []);
}

// Selectors and notes stay the draft's

#[test]
fn refuses_a_selector_the_step_did_not_have() {
    assert_eq!(
        violation(&[replace(
            "/steps/{id=s1}/tapOn/selector",
            r#"{ "label": "Buy now" }"#
        )]),
        Violation::AddsSelector(id("s1"))
    );
    assert_eq!(
        violation(&[add(
            "/steps/{id=s2}/inputText/fallbacks",
            r#"[{ "label": "Coupon" }]"#
        )]),
        Violation::AddsSelector(id("s2"))
    );
    assert_eq!(
        violation(&[replace(
            "/steps/{id=s5}/waitFor/selector",
            r#"{ "id": "checkout.progress" }"#
        )]),
        Violation::ChangesStep(id("s5"), "waitFor".to_owned())
    );
}

#[test]
fn refuses_changing_the_drafts_note() {
    assert_eq!(
        violation(&[replace("/steps/{id=s3}/note", r#""Scrolls to Pay""#)]),
        Violation::ChangesNote(id("s3"))
    );
    assert_eq!(
        violation(&[remove("/steps/{id=s3}/note")]),
        Violation::ChangesNote(id("s3"))
    );
}

// Assertions stay (boundary 6)

#[test]
fn refuses_removing_an_assertion() {
    for step in ["s6", "s7"] {
        assert_eq!(
            violation(&[remove(&format!("/steps/{{id={step}}}"))]),
            Violation::RemovesStep(id(step))
        );
    }
}

#[test]
fn refuses_replacing_an_assertion_with_another_step() {
    // Same id, so it reads as the same step changed, not as one removed.
    let replacement = r#"{ "id": "s6", "intent": "The order is confirmed", "waitFor": { "selector": { "id": "order.confirmed" } } }"#;
    assert_eq!(
        violation(&[replace("/steps/{id=s6}", replacement)]),
        Violation::ChangesAssertion(id("s6"), "assertVisible".to_owned())
    );
}

#[test]
fn refuses_loosening_an_asserted_text() {
    assert_eq!(
        violation(&[
            remove("/steps/{id=s7}/assertText/equals"),
            add("/steps/{id=s7}/assertText/contains", r#""Order""#),
        ]),
        Violation::ChangesAssertion(id("s7"), "assertText".to_owned())
    );
}

#[test]
fn refuses_retargeting_an_assertion() {
    assert_eq!(
        violation(&[replace(
            "/steps/{id=s6}/assertVisible/selector",
            r#"{ "id": "app.root" }"#
        )]),
        Violation::ChangesAssertion(id("s6"), "assertVisible".to_owned())
    );
}

#[test]
fn refuses_turning_an_assertion_into_its_opposite() {
    assert_eq!(
        violation(&[moving(
            "/steps/{id=s6}/assertVisible",
            "/steps/{id=s6}/assertNotVisible"
        )]),
        Violation::ChangesAssertion(id("s6"), "assertVisible".to_owned())
    );
}

#[test]
fn refuses_giving_an_assertion_more_time() {
    assert_eq!(
        violation(&[add("/steps/{id=s6}/timeoutMs", "60000")]),
        Violation::ChangesAssertion(id("s6"), "timeoutMs".to_owned())
    );
}

#[test]
fn refuses_touching_a_locked_step() {
    assert_eq!(
        violation(&[replace("/steps/{id=s4}/intent", r#""Pay for the order""#)]),
        Violation::ChangesLockedStep(id("s4"))
    );
    assert_eq!(
        violation(&[remove("/steps/{id=s4}")]),
        Violation::RemovesStep(id("s4"))
    );
}

#[test]
fn refuses_locking_a_step() {
    assert_eq!(
        violation(&[add("/steps/{id=s1}/locked", "true")]),
        Violation::ChangesStep(id("s1"), "locked".to_owned())
    );
    let locked = r#"{ "id": "a1", "intent": "The total shows", "assertVisible": { "selector": { "id": "order.total" } }, "locked": true }"#;
    assert_eq!(
        violation(&[add("/steps/-", locked)]),
        Violation::AddsLockedStep(id("a1"))
    );
}

// Actions stay as recorded

#[test]
fn prunes_a_detour() {
    let reviewed = review(&[remove("/steps/{id=s2}"), remove("/steps/{id=s3}")]);
    assert_eq!(ids(&reviewed), ["s0", "s1", "s4", "s5", "s6", "s7"]);
}

#[test]
fn refuses_removing_what_shapes_the_next_steps() {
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
        assert_eq!(
            violation_on(&[remove(&format!("/steps/{{id={step}}}"))], flow),
            Violation::RemovesStep(id(step))
        );
    }
}

#[test]
fn refuses_removing_a_reused_flow() {
    assert_eq!(
        violation(&[remove("/steps/{id=s0}")]),
        Violation::RemovesStep(id("s0"))
    );
}

#[test]
fn refuses_reordering_after_pruning() {
    assert_eq!(
        violation(&[
            remove("/steps/{id=s2}"),
            moving("/steps/{id=s3}", "/steps/{id=s1}")
        ]),
        Violation::ReordersSteps
    );
}

#[test]
fn refuses_reusing_a_removed_steps_id() {
    let reused = r#"{ "id": "s2", "intent": "The coupon applies", "assertVisible": { "selector": { "id": "checkout.discount" } } }"#;
    assert_eq!(
        violation(&[remove("/steps/{id=s2}"), add("/steps/-", reused)]),
        Violation::ReusesId(id("s2"))
    );
}

// Negative checks keep their actions

#[test]
fn refuses_pruning_an_action_before_a_negative_check() {
    assert_eq!(
        violation(&[remove("/steps/{id=s2}"), add("/steps/-", NEGATIVE_CHECK)]),
        Violation::WeakensNegativeCheck {
            step: id("s2"),
            check: id("a1")
        }
    );
}

#[test]
fn refuses_making_an_action_optional_before_a_negative_check() {
    assert_eq!(
        violation(&[
            add("/steps/{id=s3}/optional", "true"),
            add("/steps/-", NEGATIVE_CHECK)
        ]),
        Violation::WeakensNegativeCheck {
            step: id("s3"),
            check: id("a1")
        }
    );
}

#[test]
fn a_wait_for_absent_is_a_negative_check() {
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
    assert_eq!(
        violation_on(&[remove("/steps/{id=s1}")], flow),
        Violation::WeakensNegativeCheck {
            step: id("s1"),
            check: id("s2")
        }
    );
}

#[test]
fn prunes_an_action_after_the_last_negative_check() {
    let reviewed = review(&[
        add("/steps/{id=s1}", NEGATIVE_CHECK),
        remove("/steps/{id=s2}"),
    ]);
    assert_eq!(
        ids(&reviewed),
        ["s0", "a1", "s1", "s3", "s4", "s5", "s6", "s7"]
    );
}

#[test]
fn refuses_removing_every_assertion_with_the_actions() {
    // Pruning actions never takes a check with it.
    assert_eq!(
        violation(&[
            remove("/steps/{id=s1}"),
            remove("/steps/{id=s6}"),
            remove("/steps/{id=s7}")
        ]),
        Violation::RemovesStep(id("s6"))
    );
}

#[test]
fn refuses_reordering_steps() {
    assert_eq!(
        violation(&[moving("/steps/{id=s2}", "/steps/{id=s1}")]),
        Violation::ReordersSteps
    );
}

#[test]
fn refuses_adding_an_action() {
    let tap = r#"{ "id": "x1", "intent": "Tap Done", "tapOn": { "selector": { "id": "done" } } }"#;
    assert_eq!(
        violation(&[add("/steps/-", tap)]),
        Violation::AddsAction(id("x1"), "tapOn".to_owned())
    );
}

#[test]
fn refuses_changing_what_an_action_does() {
    assert_eq!(
        violation(&[replace("/steps/{id=s2}/inputText/text", r#""FREE100""#)]),
        Violation::ChangesStep(id("s2"), "inputText".to_owned())
    );
    assert_eq!(
        violation(&[add(
            "/steps/{id=s3}/scrollUntilVisible/direction",
            r#""up""#
        )]),
        Violation::ChangesStep(id("s3"), "scrollUntilVisible".to_owned())
    );
    assert_eq!(
        violation(&[add("/steps/{id=s5}/waitFor/state", r#""absent""#)]),
        Violation::ChangesStep(id("s5"), "waitFor".to_owned())
    );
    assert_eq!(
        violation(&[replace("/steps/{id=s5}/timeoutMs", "1000")]),
        Violation::ChangesStep(id("s5"), "timeoutMs".to_owned())
    );
}

#[test]
fn refuses_changing_the_flows_own_fields() {
    assert_eq!(
        violation(&[replace("/id", r#""shop.buy""#)]),
        Violation::ChangesFlow("id".to_owned())
    );
    assert_eq!(
        violation(&[remove("/tags")]),
        Violation::ChangesFlow("tags".to_owned())
    );
}

#[test]
fn refuses_a_patch_that_does_not_apply() {
    let Violation::DoesNotApply(error) = violation(&[remove("/steps/{id=s9}")]) else {
        panic!("Expected DoesNotApply");
    };
    assert_eq!(error.code, Code::FlowInvalid);
}

#[test]
fn violations_say_why() {
    assert!(
        Violation::ChangesAssertion(id("s6"), "assertVisible".to_owned())
            .to_string()
            .contains("never drop, retarget or loosen")
    );
}
