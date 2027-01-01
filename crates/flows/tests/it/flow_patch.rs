//! JSON Patch over a flow, steps addressed by id.

use crate::support;

use crampet_flows::{
    Action, ElementSelector, Flow, FlowPatch, Grade, Kind, Operation, Pointer, SelectorKeys, Step,
    StepId,
};
use crampet_primitives::error::Code;
use crampet_primitives::{Point, Role};
use crampet_yaml::Value;
use support::{by_id, equals, selector, sign_in};

/// A patch as an agent writes it: a JSON Patch document.
fn patch(json: &str) -> FlowPatch {
    serde_json::from_str(json).unwrap()
}

/// The `FLOW_INVALID` message applying `json` to the sign-in flow returns.
fn failure(json: &str) -> String {
    let error = patch(json).applied(&sign_in()).unwrap_err();
    assert_eq!(error.code, Code::FlowInvalid);
    error.message
}

fn selector_of(step: Option<&Step>) -> Option<&ElementSelector> {
    step.and_then(|step| step.action.selector())
}

fn step_ids(flow: &Flow) -> Vec<&str> {
    flow.steps.iter().map(|step| step.id.as_str()).collect()
}

fn role_button_sign_in() -> ElementSelector {
    selector(SelectorKeys {
        role: Some(Role::Button),
        label: Some(equals("Sign in")),
        ..SelectorKeys::default()
    })
}

fn string(text: &str) -> Value {
    Value::String(text.to_owned())
}

#[test]
fn replacing_a_selector_keeps_the_rest_of_the_step() {
    // When a step's selector is replaced
    let patched = patch(
        r#"[{ "op": "replace", "path": "/steps/{id=s4}/tapOn/selector",
         "value": { "id": "signIn.continue" } }]"#,
    )
    .applied(&sign_in())
    .unwrap();

    // Then the selector and grade change, and the note stays
    assert_eq!(
        selector_of(patched.step("s4")),
        Some(&by_id("signIn.continue"))
    );
    assert_eq!(patched.step("s4").unwrap().grade(), Some(Grade::A));
    assert_eq!(
        patched.step("s4").unwrap().note,
        sign_in().step("s4").unwrap().note
    );
}

#[test]
fn a_selectors_keys_can_be_added_replaced_and_removed() {
    // When each kind of key operation is applied
    let patched = patch(
        r#"[
        { "op": "replace", "path": "/steps/{id=s4}/tapOn/selector/label", "value": "Sign in" },
        { "op": "add", "path": "/steps/{id=s4}/tapOn/selector/index", "value": 1 },
        { "op": "remove", "path": "/steps/{id=s4}/tapOn/selector/role" }
      ]"#,
    )
    .applied(&sign_in())
    .unwrap();

    // Then the selector has the result
    assert_eq!(
        selector_of(patched.step("s4")),
        Some(&selector(SelectorKeys {
            label: Some(equals("Sign in")),
            index: Some(1),
            ..SelectorKeys::default()
        }))
    );
}

#[test]
fn fallbacks_can_be_added_and_removed() {
    // When fallbacks are added at the front, the start and the end
    let added = patch(
        r#"[
        { "op": "add", "path": "/steps/{id=s4}/tapOn/fallbacks", "value": [{ "label": "Go" }] },
        { "op": "add", "path": "/steps/{id=s4}/tapOn/fallbacks/0", "value": { "text": "OK" } },
        { "op": "add", "path": "/steps/{id=s4}/tapOn/fallbacks/-", "value": { "point": { "x": 0.5, "y": 0.9 } } }
      ]"#,
    )
    .applied(&sign_in())
    .unwrap();

    // Then they're in that order
    let Action::TapOn(target) = &added.step("s4").unwrap().action else {
        panic!("s4 isn't a tap");
    };
    assert_eq!(
        target.fallbacks,
        [
            selector(SelectorKeys {
                text: Some(equals("OK")),
                ..SelectorKeys::default()
            }),
            selector(SelectorKeys {
                label: Some(equals("Go")),
                ..SelectorKeys::default()
            }),
            selector(SelectorKeys {
                point: Some(Point::new(0.5, 0.9)),
                ..SelectorKeys::default()
            }),
        ]
    );

    // And removing the last one leaves an empty list, which doesn't read
    assert_eq!(
        failure(r#"[{ "op": "remove", "path": "/steps/{id=s1}/tapOn/fallbacks/0" }]"#),
        "patched flow at /steps/{id=s1}/tapOn/fallbacks: `fallbacks` is empty"
    );

    // But the key itself can go
    let removed = patch(r#"[{ "op": "remove", "path": "/steps/{id=s1}/tapOn/fallbacks" }]"#)
        .applied(&sign_in())
        .unwrap();
    assert!(!removed.yaml().contains("fallbacks"));
}

#[test]
fn a_fallback_can_be_promoted_to_the_selector() {
    // When the fallback is moved over the selector, the cheapest heal
    let patched = patch(
        r#"[{ "op": "move", "from": "/steps/{id=s1}/tapOn/fallbacks/0",
         "path": "/steps/{id=s1}/tapOn/selector" },
       { "op": "remove", "path": "/steps/{id=s1}/tapOn/fallbacks" }]"#,
    )
    .applied(&sign_in())
    .unwrap();

    // Then it's the selector, with no fallback left
    let Action::TapOn(target) = &patched.step("s1").unwrap().action else {
        panic!("s1 isn't a tap");
    };
    assert_eq!(target.selector, role_button_sign_in());
    assert_eq!(target.fallbacks, [] as [crampet_flows::ElementSelector; 0]);
}

#[test]
fn a_step_is_added_before_the_one_named_or_at_the_end() {
    // When steps are added before `s5` and at `-`
    let patched = patch(
        r#"[
        { "op": "add", "path": "/steps/{id=s5}",
          "value": { "id": "s4b", "intent": "Wait for the home screen",
                     "waitFor": { "selector": { "id": "home.title" } } } },
        { "op": "add", "path": "/steps/-",
          "value": { "id": "s7", "intent": "Sign out", "tapOn": { "selector": { "id": "settings.signOut" } } } }
      ]"#,
    )
    .applied(&sign_in())
    .unwrap();

    // Then they're in those places
    assert_eq!(
        step_ids(&patched),
        ["s1", "s2", "s3", "s4", "s4b", "s5", "s6", "s7"]
    );
    assert_eq!(patched.step("s4b").unwrap().action.kind(), Kind::WaitFor);
}

#[test]
fn steps_can_be_removed_replaced_and_moved() {
    // When each is applied
    let patched = patch(
        r#"[
        { "op": "remove", "path": "/steps/{id=s2}" },
        { "op": "replace", "path": "/steps/{id=s3}",
          "value": { "id": "s3", "intent": "Use the saved password", "tapOn": { "selector": { "id": "signIn.saved" } } } },
        { "op": "move", "from": "/steps/{id=s5}", "path": "/steps/{id=s4}" }
      ]"#,
    )
    .applied(&sign_in())
    .unwrap();

    // Then the steps are in the new order
    assert_eq!(step_ids(&patched), ["s1", "s3", "s5", "s4", "s6"]);
    assert_eq!(patched.step("s3").unwrap().intent, "Use the saved password");
}

#[test]
fn a_value_can_be_tested_and_copied() {
    // When passing tests are followed by a copy
    let patched = patch(
        r#"[
        { "op": "test", "path": "/steps/{id=s6}/locked", "value": true },
        { "op": "test", "path": "/steps/{id=s4}/tapOn/selector", "value": { "label": "Continue", "role": "button" } },
        { "op": "copy", "from": "/steps/{id=s1}/tapOn/fallbacks", "path": "/steps/{id=s5}/tapOn/fallbacks" }
      ]"#,
    )
    .applied(&sign_in())
    .unwrap();

    // Then the copy is there
    let Action::TapOn(target) = &patched.step("s5").unwrap().action else {
        panic!("s5 isn't a tap");
    };
    assert_eq!(target.fallbacks, [role_button_sign_in()]);
}

#[test]
fn a_patch_applies_to_its_base_kept_as_canonical_text() {
    // Given a proposal's base text and patch (D23)
    let base = sign_in().yaml();
    let patch = FlowPatch::new(vec![Operation::Replace(
        Pointer::step("s4", &["intent"]),
        string("Tap Continue"),
    )]);

    // When / Then the text read back patches like the flow
    assert_eq!(
        patch.applied(&Flow::parse(&base, None).unwrap()).unwrap(),
        patch.applied(&sign_in()).unwrap()
    );

    // And a flow edited since has a different text
    let edited = FlowPatch::new(vec![Operation::Replace(
        Pointer::step("s5", &["intent"]),
        string("Open Settings"),
    )])
    .applied(&sign_in())
    .unwrap();
    assert_ne!(edited.yaml(), base);
}

#[test]
fn an_operation_that_doesnt_apply_is_named() {
    // Given a patch per way of not applying
    let cases = [
        (
            r#"[{ "op": "test", "path": "/name", "value": "Sign in and open Settings" },
                { "op": "remove", "path": "/steps/{id=s9}" }]"#,
            "Patch operation 2 (remove /steps/{id=s9}): No step has the id s9",
        ),
        (
            r#"[{ "op": "replace", "path": "/steps/{id=s4}/tapOn/target", "value": {} }]"#,
            "Patch operation 1 (replace /steps/{id=s4}/tapOn/target): \
             `/steps/{id=s4}/tapOn/target` doesn't exist",
        ),
        (
            r#"[{ "op": "add", "path": "/steps/{id=s4}/intent/x", "value": 1 }]"#,
            "Patch operation 1 (add /steps/{id=s4}/intent/x): \
             `/steps/{id=s4}/intent` has no `x`: it's \"Submit the sign-in form\"",
        ),
        (
            r#"[{ "op": "test", "path": "/steps/{id=s6}/locked", "value": false }]"#,
            "Patch operation 1 (test /steps/{id=s6}/locked): \
             `/steps/{id=s6}/locked` is true, not false",
        ),
        (
            r#"[{ "op": "remove", "path": "/steps/{id=s1}/tapOn/fallbacks/1" }]"#,
            "`/steps/{id=s1}/tapOn/fallbacks` has no item `1`",
        ),
        (
            r#"[{ "op": "remove", "path": "/steps/{id=s1}/tapOn/fallbacks/01" }]"#,
            "has no item `01`",
        ),
        (
            r#"[{ "op": "remove", "path": "/steps/-" }]"#,
            "`/steps/-` is past the end: only `add`, `move` and `copy` go there",
        ),
        (
            r#"[{ "op": "move", "from": "/steps/{id=s1}/tapOn",
                  "path": "/steps/{id=s1}/tapOn/x" }]"#,
            "`/steps/{id=s1}/tapOn/x` is inside `/steps/{id=s1}/tapOn`, \
             so it can't be moved there",
        ),
        (
            r#"[{ "op": "remove", "path": "" }]"#,
            "Patch operation 1 (remove ): The whole flow can't be removed",
        ),
    ];
    for (json, expected) in cases {
        // When applied
        let message = failure(json);

        // Then the operation and the reason are named
        assert!(message.ends_with(expected), "{json}: {message}");
    }
}

#[test]
fn a_step_addressed_by_position_is_refused_with_a_hint() {
    // When a step is addressed by its position
    let error = FlowPatch::new(vec![Operation::Remove(Pointer::parse("/steps/0").unwrap())])
        .applied(&sign_in())
        .unwrap_err();

    // Then it's refused, with the way to append
    assert_eq!(
        error.message,
        "Patch operation 1 (remove /steps/0): Steps are addressed by id, not by position: \
         `/steps/{id=…}`"
    );
    assert_eq!(
        error.hint.as_deref(),
        Some("To add a step at the end, use `/steps/-`")
    );
}

#[test]
fn the_patched_flow_is_read_as_strictly_as_a_file() {
    // Given patches that apply but leave an invalid flow
    let cases = [
        (
            r#"[{ "op": "remove", "path": "/steps/{id=s4}/tapOn/selector" }]"#,
            "patched flow at /steps/{id=s4}/tapOn: `selector` is missing",
        ),
        (
            r#"[{ "op": "add", "path": "/steps/{id=s4}/tapOn/selectr", "value": {} }]"#,
            "patched flow at /steps/{id=s4}/tapOn/selectr: Unknown key `selectr` in tapOn",
        ),
        // A number written as text is text, as in a file.
        (
            r#"[{ "op": "add", "path": "/steps/{id=s4}/timeoutMs", "value": "500" }]"#,
            "patched flow at /steps/{id=s4}/timeoutMs: \
             Expected a whole number, found text `500`",
        ),
        (
            r#"[{ "op": "replace", "path": "/crampet", "value": 1 }]"#,
            "patched flow at /crampet: This Crampet reads flow format 0, not 1",
        ),
        (
            r#"[{ "op": "replace", "path": "/steps/{id=s4}/tapOn/selector", "value": {} }]"#,
            "patched flow at /steps/{id=s4}/tapOn/selector: A selector needs at least one key",
        ),
        (
            r#"[{ "op": "add", "path": "/steps/{id=s6}/optional", "value": true }]"#,
            "patched flow at /steps/{id=s6}: A locked step can't be optional",
        ),
        (
            r#"[{ "op": "copy", "from": "/steps/{id=s1}", "path": "/steps/-" }]"#,
            "patched flow: Two steps have the id `s1`",
        ),
    ];
    for (json, expected) in cases {
        // When applied
        let message = failure(json);

        // Then the result is refused, naming the place
        assert_eq!(message, expected, "{json}");
    }
}

#[test]
fn a_patch_survives_a_json_round_trip() {
    // Given an agent's JSON, with a null value and an unknown member
    let json = r#"[
        { "op": "add", "path": "/steps/{id=s4}/note", "value": null },
        { "op": "move", "from": "/steps/{id=s5}", "path": "/steps/-" },
        { "op": "test", "path": "/steps/{id=s1}/tapOn/fallbacks/0/label", "value": "Sign in", "x": 1 }
      ]"#;

    // When decoded
    let decoded = patch(json);

    // Then the operations are these
    assert_eq!(
        decoded.operations,
        [
            Operation::Add(Pointer::step("s4", &["note"]), Value::Null),
            Operation::Move {
                from: Pointer::step("s5", &[]),
                to: Pointer::parse("/steps/-").unwrap(),
            },
            Operation::Test(
                Pointer::step("s1", &["tapOn", "fallbacks", "0", "label"]),
                string("Sign in"),
            ),
        ]
    );

    // And encoding them gives the same patch
    let encoded = serde_json::to_string(&decoded).unwrap();
    assert_eq!(
        serde_json::from_str::<FlowPatch>(&encoded).unwrap(),
        decoded
    );
}

#[test]
fn a_malformed_operation_doesnt_decode() {
    // Given an unknown op, missing members and a relative path
    for json in [
        r#"[{ "op": "rename", "path": "/name" }]"#,
        r#"[{ "op": "add", "path": "/name" }]"#,
        r#"[{ "op": "move", "path": "/name" }]"#,
        r#"[{ "op": "remove", "path": "steps/{id=s1}" }]"#,
    ] {
        // When / Then it doesn't decode
        assert!(serde_json::from_str::<FlowPatch>(json).is_err(), "{json}");
    }
}

#[test]
fn a_pointer_parses_and_spells_step_ids_and_escapes() {
    // When / Then a step pointer gives its id and the rest
    let pointer = Pointer::parse("/steps/{id=s4}/tapOn/selector").unwrap();
    assert_eq!(pointer.step_id(), Some(StepId::from("s4")));
    assert_eq!(
        pointer.tokens_in_step(),
        Some(&["tapOn".to_owned(), "selector".to_owned()][..])
    );
    assert_eq!(pointer, Pointer::step("s4", &["tapOn", "selector"]));
    assert_eq!(
        Pointer::parse("/steps/{id=s4}")
            .unwrap()
            .tokens_in_step()
            .map(<[String]>::is_empty),
        Some(true)
    );
    assert_eq!(Pointer::parse("/name").unwrap().step_id(), None);

    // And `~0` and `~1` are unescaped and escaped again
    let escaped = Pointer::parse("/a~1b/c~0d/~01").unwrap();
    assert_eq!(escaped.tokens, ["a/b", "c~d", "~1"]);
    assert_eq!(escaped.to_string(), "/a~1b/c~0d/~01");

    // And the root is empty, while a bad escape or a relative path is refused
    assert_eq!(
        Pointer::parse("").unwrap().tokens,
        [] as [std::string::String; 0]
    );
    assert!(Pointer::parse("/a~2").is_err());
    assert!(Pointer::parse("a").is_err());
}
