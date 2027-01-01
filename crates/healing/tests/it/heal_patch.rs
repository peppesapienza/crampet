//! The patch invariants of docs/07-healing.md, boundaries 5 and 6.

use std::collections::BTreeSet;

use crampet_flows::{Flow, FlowPatch, StepId};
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

#[test]
fn a_heal_may_change_how_a_step_finds_its_element_or_gets_there() {
    // Given one allowed repair of each kind
    let dismissal = add(
        "/steps/{id=s2}",
        &step(
            "s1b",
            r#""optional": true, "tapOn": { "selector": { "id": "promo.close" } }"#,
        ),
    );
    let cases = [
        (
            "a selector",
            vec![replace(
                "/steps/{id=s1}/tapOn/selector",
                r#"{ "id": "product.0" }"#,
            )],
            Change::Selector,
        ),
        (
            "the selectors of a field and a wait",
            vec![
                replace("/steps/{id=s2}/inputText/selector/id", r#""coupon""#),
                replace("/steps/{id=s5}/waitFor/selector/id", r#""spinner""#),
            ],
            Change::Selector,
        ),
        (
            "an added fallback",
            vec![add(
                "/steps/{id=s1}/tapOn/fallbacks/-",
                r#"{ "text": "Mug" }"#,
            )],
            Change::Fallback,
        ),
        (
            "all fallbacks removed by their key",
            vec![remove("/steps/{id=s1}/tapOn/fallbacks")],
            Change::Fallback,
        ),
        (
            "how a step scrolls",
            vec![
                add("/steps/{id=s3}/scrollUntilVisible/direction", r#""up""#),
                add("/steps/{id=s3}/scrollUntilVisible/maxScrolls", "20"),
            ],
            Change::Scroll,
        ),
        (
            "an optional dismissal",
            vec![dismissal],
            Change::OptionalStep,
        ),
    ];
    for (name, operations, change) in cases {
        // When checked
        let healed = heal(&operations);

        // Then it's allowed, as that kind of change
        assert_eq!(healed.changes, changes(&[change]), "{name}");
    }
}

#[test]
fn a_wait_can_be_inserted_before_a_step() {
    // Given a wait before the locked payment
    let operations = [wait_step()];

    // When checked
    let healed = heal(&operations);

    // Then it's in its place
    assert_eq!(healed.changes, changes(&[Change::WaitFor]));
    let ids: Vec<&str> = healed.patched.steps.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["s1", "s2", "s3", "s3b", "s4", "s5", "s6", "s7"]);
}

#[test]
fn steps_through_a_new_screen_can_be_inserted() {
    // When a tap and an assertion are inserted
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

    // Then both are kept, beside the flow's two assertions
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
fn removing_the_last_fallback_by_index_doesnt_apply() {
    // When the only fallback is removed by index
    let Violation::DoesNotApply(error) = violation(&[remove("/steps/{id=s1}/tapOn/fallbacks/0")])
    else {
        panic!("Expected DoesNotApply");
    };

    // Then the empty list it leaves doesn't read
    assert!(
        error.message.contains("`fallbacks` is empty"),
        "{}",
        error.message
    );
}

#[test]
fn every_change_of_a_full_patch_is_collected() {
    // When a patch uses all the operations it may
    let healed = heal(&[
        test("/steps/{id=s1}/intent", r#""Open the first product""#),
        replace("/steps/{id=s1}/tapOn/selector/id", r#""product.0""#),
        replace("/steps/{id=s1}/tapOn/fallbacks/0", r#"{ "text": "Mug" }"#),
        add("/steps/{id=s3}/scrollUntilVisible/direction", r#""up""#),
        wait_step(),
    ]);

    // Then every kind of change is listed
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

#[test]
fn a_patch_that_changes_nothing_is_refused() {
    // When / Then an empty patch is refused
    assert_eq!(violation(&[]), Violation::ChangesNothing);

    // And so is one that only tests
    assert_eq!(
        violation(&[test("/steps/{id=s4}/locked", "true")]),
        Violation::ChangesNothing
    );
}

#[test]
fn more_operations_than_the_limit_are_refused() {
    // Given an operation
    let check = test("/name", r#""Check out""#);

    // When / Then six are over the default limit
    assert_eq!(
        violation(&vec![check.clone(); 6]),
        Violation::TooLarge {
            operations: 6,
            limit: 5
        }
    );

    // And two are over a limit of one
    assert_eq!(
        heal_with(&[wait_step(), check], 1).unwrap_err(),
        Violation::TooLarge {
            operations: 2,
            limit: 1
        }
    );
}

#[test]
fn a_patch_that_doesnt_apply_is_refused_with_why() {
    // When a missing step is removed
    let violation = violation(&[remove("/steps/{id=s9}")]);

    // Then the flow's error comes with it
    let Violation::DoesNotApply(error) = violation else {
        panic!("Expected DoesNotApply, got {violation:?}");
    };
    assert_eq!(error.code, Code::FlowInvalid);
    assert!(error.message.contains("s9"));
}

#[test]
fn changing_the_flow_itself_is_refused() {
    // Given a change to each of the flow's own fields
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
        // When / Then it's refused by name
        assert_eq!(
            violation(&[operation]),
            Violation::ChangesFlow(field.to_owned())
        );
    }
}

#[test]
fn changing_a_locked_step_or_an_assertion_is_refused() {
    // Given each way of weakening one (boundary 6)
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
        // When / Then it's refused as a protected step
        assert_eq!(
            violation(&[operation]),
            Violation::ChangesProtectedStep(id(step_id))
        );
    }
}

#[test]
fn changing_what_a_step_does_is_refused() {
    // Given a change to each field a heal may not touch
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
        // When / Then it's refused by name
        assert_eq!(
            violation(&[operation]),
            Violation::ChangesStep(id(step_id), field.to_owned())
        );
    }
}

#[test]
fn removing_reordering_or_locking_steps_is_refused() {
    // Given each way of rewriting the journey
    let moving = r#"{ "op": "move", "from": "/steps/{id=s3}", "path": "/steps/{id=s2}" }"#;
    let locked = step(
        "s8",
        r#""locked": true, "tapOn": { "selector": { "id": "order.done" } }"#,
    );
    let cases = [
        (remove("/steps/{id=s3}"), Violation::RemovesStep(id("s3"))),
        (moving.to_owned(), Violation::ReordersSteps),
        (
            add("/steps/-", &locked),
            Violation::AddsLockedStep(id("s8")),
        ),
    ];
    for (operation, expected) in cases {
        // When checked
        let refused = violation(&[operation]);

        // Then it's refused for that reason
        assert_eq!(refused, expected);
    }
}

#[test]
fn a_violation_tells_the_healer_what_to_change() {
    // When / Then a protected step is named
    assert!(
        Violation::ChangesProtectedStep(id("s6"))
            .to_string()
            .contains("`s6`")
    );

    // And too large a patch points at the journey
    assert!(
        Violation::TooLarge {
            operations: 6,
            limit: 5
        }
        .to_string()
        .contains("journey")
    );
}
