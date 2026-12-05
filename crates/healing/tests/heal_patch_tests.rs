//! Ported from `HealPatchTests`: the patch invariants of docs/07-healing.md, boundaries 5 and 6.

use std::collections::BTreeSet;

use crampet_flows::{Flow, FlowPatch, Grade, StepId};
use crampet_healing::HealPatch;
use crampet_healing::heal_patch::{Change, Violation};
use crampet_primitives::error::Code;

/// A checkout with one step of each kind a heal meets: s1 taps with a fallback, s4 is a locked
/// tap, s6 and s7 are assertions.
const CHECKOUT: &str = r#"crampet: 0
id: shop.checkout
name: Check out
intent: Buy the first product and see the order confirmed
tags: [shop]
steps:
  - id: s1
    intent: Open the first product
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
  - id: s4
    intent: Pay
    tapOn:
      selector: { id: "checkout.pay" }
    locked: true
  - id: s5
    intent: Wait for the payment to finish
    waitFor:
      selector: { id: "checkout.spinner" }
      state: absent
  - id: s6
    intent: The order is confirmed
    assertVisible:
      selector: { id: "order.confirmed" }
  - id: s7
    intent: The confirmation names the order
    assertText:
      selector: { id: "order.title" }
      contains: "Order"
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

fn test(path: &str, value: &str) -> String {
    op("test", path, Some(value))
}

/// `operations`, each a JSON Patch operation, checked against the checkout.
fn heal_with(operations: &[String], max_operations: usize) -> Result<HealPatch, Violation> {
    // The test's own flow or patch must read.
    let flow = Flow::parse(CHECKOUT, None).unwrap();
    let patch: FlowPatch = serde_json::from_str(&format!("[{}]", operations.join(","))).unwrap();
    HealPatch::new(patch, &flow, max_operations)
}

fn heal(operations: &[String]) -> HealPatch {
    heal_with(operations, HealPatch::DEFAULT_MAX_OPERATIONS).unwrap()
}

/// The violation checking `operations` throws.
fn violation(operations: &[String]) -> Violation {
    match heal_with(operations, HealPatch::DEFAULT_MAX_OPERATIONS) {
        Ok(healed) => panic!("Expected a violation, got {:?}", healed.changes),
        Err(violation) => violation,
    }
}

/// A step `{ "id": id, "intent": …, <fields> }`, as JSON.
fn step(id: &str, fields: &str) -> String {
    format!("{{ \"id\": \"{id}\", \"intent\": \"Reach the same place\", {fields} }}")
}

fn wait_step() -> String {
    add(
        "/steps/{id=s4}",
        &step(
            "s3b",
            r#""waitFor": { "selector": { "id": "checkout.pay" } }"#,
        ),
    )
}

/// s1 waiting for the product instead of tapping it.
const FIRST_PRODUCT_AS_A_WAIT: &str = r#"{ "id": "s1", "intent": "Open the first product",
    "waitFor": { "selector": { "id": "products.first" } } }"#;

fn changes(changes: &[Change]) -> BTreeSet<Change> {
    changes.iter().copied().collect()
}

fn id(raw: &str) -> StepId {
    StepId::from(raw)
}

// What a heal may change

#[test]
fn replaces_a_steps_selector() {
    let healed = heal(&[replace(
        "/steps/{id=s1}/tapOn/selector",
        r#"{ "id": "product.0" }"#,
    )]);
    assert_eq!(healed.changes, changes(&[Change::Selector]));
    assert_eq!(healed.patched.step("s1").unwrap().grade(), Some(Grade::A));
}

#[test]
fn adds_a_fallback() {
    let healed = heal(&[add(
        "/steps/{id=s1}/tapOn/fallbacks/-",
        r#"{ "text": "Mug" }"#,
    )]);
    assert_eq!(healed.changes, changes(&[Change::Fallback]));
}

#[test]
fn replaces_the_selectors_of_a_field_and_a_wait() {
    let healed = heal(&[
        replace("/steps/{id=s2}/inputText/selector/id", r#""coupon""#),
        replace("/steps/{id=s5}/waitFor/selector/id", r#""spinner""#),
    ]);
    assert_eq!(healed.changes, changes(&[Change::Selector]));
}

#[test]
fn changes_how_a_step_scrolls() {
    let healed = heal(&[
        add("/steps/{id=s3}/scrollUntilVisible/direction", r#""up""#),
        add("/steps/{id=s3}/scrollUntilVisible/maxScrolls", "20"),
    ]);
    assert_eq!(healed.changes, changes(&[Change::Scroll]));
}

#[test]
fn inserts_a_wait() {
    let healed = heal(&[wait_step()]);
    assert_eq!(healed.changes, changes(&[Change::WaitFor]));
    let ids: Vec<&str> = healed.patched.steps.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["s1", "s2", "s3", "s3b", "s4", "s5", "s6", "s7"]);
}

#[test]
fn inserts_an_optional_dismissal() {
    let healed = heal(&[add(
        "/steps/{id=s2}",
        &step(
            "s1b",
            r#""optional": true, "tapOn": { "selector": { "id": "promo.close" } }"#,
        ),
    )]);
    assert_eq!(healed.changes, changes(&[Change::OptionalStep]));
}

#[test]
fn inserts_steps_through_a_new_screen() {
    let healed = heal(&[
        add(
            "/steps/{id=s2}",
            &step("s1b", r#""tapOn": { "selector": { "id": "size.m" } }"#),
        ),
        add(
            "/steps/{id=s2}",
            &step(
                "s1c",
                r#""assertVisible": { "selector": { "id": "basket.item" } }"#,
            ),
        ),
    ]);
    assert_eq!(healed.changes, changes(&[Change::InsertSteps]));
    assert_eq!(
        healed
            .patched
            .steps
            .iter()
            .filter(|step| step.action.is_assertion())
            .count(),
        3
    );
}

#[test]
fn removes_all_fallbacks_by_their_key() {
    let healed = heal(&[remove("/steps/{id=s1}/tapOn/fallbacks")]);
    assert_eq!(healed.changes, changes(&[Change::Fallback]));
}

#[test]
fn removing_the_last_fallback_by_index_leaves_an_empty_list_and_does_not_apply() {
    let Violation::DoesNotApply(error) = violation(&[remove("/steps/{id=s1}/tapOn/fallbacks/0")])
    else {
        panic!("Expected DoesNotApply");
    };
    assert!(
        error.message.contains("`fallbacks` is empty"),
        "{}",
        error.message
    );
}

#[test]
fn collects_every_change_up_to_the_limit() {
    let healed = heal(&[
        test("/steps/{id=s1}/intent", r#""Open the first product""#),
        replace("/steps/{id=s1}/tapOn/selector/id", r#""product.0""#),
        replace("/steps/{id=s1}/tapOn/fallbacks/0", r#"{ "text": "Mug" }"#),
        add("/steps/{id=s3}/scrollUntilVisible/direction", r#""up""#),
        wait_step(),
    ]);
    assert_eq!(
        healed.changes,
        changes(&[
            Change::Selector,
            Change::Fallback,
            Change::Scroll,
            Change::WaitFor
        ])
    );
    assert_eq!(
        healed.patch.operations.len(),
        HealPatch::DEFAULT_MAX_OPERATIONS
    );
}

// What it may not

#[test]
fn refuses_a_patch_that_changes_nothing() {
    assert_eq!(violation(&[]), Violation::ChangesNothing);
    assert_eq!(
        violation(&[test("/steps/{id=s4}/locked", "true")]),
        Violation::ChangesNothing
    );
}

#[test]
fn refuses_more_operations_than_the_limit() {
    let check = test("/name", r#""Check out""#);
    assert_eq!(
        violation(&vec![check.clone(); 6]),
        Violation::TooLarge {
            operations: 6,
            limit: 5
        }
    );
    assert_eq!(
        heal_with(&[wait_step(), check], 1).unwrap_err(),
        Violation::TooLarge {
            operations: 2,
            limit: 1
        }
    );
}

#[test]
fn refuses_a_patch_that_does_not_apply() {
    let violation = violation(&[remove("/steps/{id=s9}")]);
    let Violation::DoesNotApply(error) = violation else {
        panic!("Expected DoesNotApply, got {violation:?}");
    };
    assert_eq!(error.code, Code::FlowInvalid);
    assert!(error.message.contains("s9"));
}

#[test]
fn refuses_changes_to_the_flow_itself() {
    for (operation, field) in [
        (replace("/intent", r#""Buy anything""#), "intent"),
        (add("/tags/-", r#""smoke""#), "tags"),
        (add("/env", r#"["staging"]"#), "env"),
        (
            add(
                "/preconditions",
                r#"{ "launchApp": { "clearState": true } }"#,
            ),
            "preconditions",
        ),
    ] {
        assert_eq!(
            violation(&[operation]),
            Violation::ChangesFlow(field.to_owned())
        );
    }
}

#[test]
fn refuses_changes_to_locked_steps_and_assertions() {
    for (operation, step_id) in [
        // An assertion's selector, its expectation, the assertion itself.
        (
            replace("/steps/{id=s6}/assertVisible/selector/id", r#""ok""#),
            "s6",
        ),
        (
            replace("/steps/{id=s7}/assertText/contains", r#""Receipt""#),
            "s7",
        ),
        (remove("/steps/{id=s6}"), "s6"),
        (
            replace(
                "/steps/{id=s6}",
                &step("s6", r#""waitFor": { "selector": { "id": "ok" } }"#),
            ),
            "s6",
        ),
        // A locked step's selector, its fallbacks, its lock, the step itself.
        (
            replace("/steps/{id=s4}/tapOn/selector/id", r#""pay""#),
            "s4",
        ),
        (
            add("/steps/{id=s4}/tapOn/fallbacks", r#"[{ "text": "Pay" }]"#),
            "s4",
        ),
        (remove("/steps/{id=s4}/locked"), "s4"),
        (remove("/steps/{id=s4}"), "s4"),
    ] {
        assert_eq!(
            violation(&[operation]),
            Violation::ChangesProtectedStep(id(step_id))
        );
    }
}

#[test]
fn refuses_removing_a_step() {
    assert_eq!(
        violation(&[remove("/steps/{id=s3}")]),
        Violation::RemovesStep(id("s3"))
    );
}

#[test]
fn refuses_reordering_steps() {
    let moving = r#"{ "op": "move", "from": "/steps/{id=s3}", "path": "/steps/{id=s2}" }"#;
    assert_eq!(violation(&[moving.to_owned()]), Violation::ReordersSteps);
}

#[test]
fn refuses_changes_beyond_how_a_step_is_done() {
    for (operation, step_id, field) in [
        (
            replace("/steps/{id=s1}/intent", r#""Open a product""#),
            "s1",
            "intent",
        ),
        (add("/steps/{id=s2}/optional", "true"), "s2", "optional"),
        (add("/steps/{id=s2}/timeoutMs", "30000"), "s2", "timeoutMs"),
        (add("/steps/{id=s1}/locked", "true"), "s1", "locked"),
        (add("/steps/{id=s1}/note", r#""Healed""#), "s1", "note"),
        (
            replace("/steps/{id=s2}/inputText/text", r#""FREE""#),
            "s2",
            "inputText",
        ),
        (
            add("/steps/{id=s2}/inputText/mode", r#""append""#),
            "s2",
            "inputText",
        ),
        (
            replace("/steps/{id=s5}/waitFor/state", r#""visible""#),
            "s5",
            "waitFor",
        ),
        (
            replace("/steps/{id=s1}", FIRST_PRODUCT_AS_A_WAIT),
            "s1",
            "tapOn",
        ),
    ] {
        assert_eq!(
            violation(&[operation]),
            Violation::ChangesStep(id(step_id), field.to_owned())
        );
    }
}

#[test]
fn refuses_adding_a_locked_step() {
    let locked = step(
        "s8",
        r#""locked": true, "tapOn": { "selector": { "id": "order.done" } }"#,
    );
    assert_eq!(
        violation(&[add("/steps/-", &locked)]),
        Violation::AddsLockedStep(id("s8"))
    );
}

#[test]
fn explains_a_violation_to_the_healer() {
    assert!(
        Violation::ChangesProtectedStep(id("s6"))
            .to_string()
            .contains("`s6`")
    );
    assert!(
        Violation::TooLarge {
            operations: 6,
            limit: 5
        }
        .to_string()
        .contains("journey")
    );
}
