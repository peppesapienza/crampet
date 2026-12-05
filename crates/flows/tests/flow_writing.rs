//! Ported from `FlowWritingTests`.

mod support;

use crampet_flows::Flow;
use support::{every_core_action, sign_in_text};

/// The fixture flow is in canonical form: reading and writing it gives the same bytes.
#[test]
fn writes_the_fixture_flow_back_unchanged() {
    let text = sign_in_text();
    assert_eq!(Flow::parse(&text, None).unwrap().yaml(), text);
}

/// However a flow is laid out, it reads back as the same flow and has one canonical text.
#[test]
fn canonicalises_layout() {
    let messy = Flow::parse(
        r#"crampet: 0
name: 'Sign in'
id: auth.login
intent: >-
  Sign in
  quickly
steps:
- intent: Submit
  id: s1
  tapOn:
    fallbacks:
    - {label: Continue}
    selector:
      role: button
      label: "Continue"
- {id: s2, intent: Type, inputText: {text: 'x', mode: replace}}"#,
        None,
    )
    .unwrap();
    assert_eq!(
        messy.yaml(),
        r#"crampet: 0
id: auth.login
name: Sign in
intent: Sign in quickly
steps:
  - id: s1
    intent: Submit
    tapOn:
      selector: { role: button, label: "Continue" }
      fallbacks: [{ label: "Continue" }]
  - id: s2
    intent: Type
    inputText:
      text: "x"
"#
    );
    assert_eq!(Flow::parse(&messy.yaml(), None).unwrap(), messy);
}

/// Everything the reader accepts survives a write and a read.
#[test]
fn round_trips_every_core_action() {
    let flow = every_core_action();
    let text = flow.yaml();
    assert_eq!(Flow::parse(&text, None).unwrap(), flow, "{text}");
    let expected = [
        "name: \"yes\"",
        "intent: \"Pay: then check\"",
        "tags: [smoke, \"has,comma\"]",
        "permissions: { camera: allow, photos: reset }",
        "  systemPrompts: show\n",
        "environment: { A: \"1\", TOKEN: \"${secrets.TOKEN}\" }",
        r#"selector: { role: cell, index: 2, childOf: { id: "pay.list" }, below: { text: { contains: "Cards" } } }"#,
        "selector: { point: { x: 0.5, y: 0.82 } }",
        r#"note: "Line one\nline \"two\"""#,
        r#"text: "$4.99 and $${literal}""#,
        "launchApp: {}",
        "hideKeyboard: {}",
    ];
    for line in expected {
        assert!(text.contains(line), "{line:?} isn't in\n{text}");
    }
}

/// A heal proposal is superseded when its base flow's canonical text differs from the current
/// one (D23), so layout must not change the text and content must.
#[test]
fn canonical_form_follows_content_not_layout() {
    let text = sign_in_text();
    let flow = Flow::parse(&text, None).unwrap();
    let relaid_out = Flow::parse(
        &text.replace(
            "selector: { id: \"settings.signOut\" }",
            "selector:\n        id: 'settings.signOut'",
        ),
        None,
    )
    .unwrap();
    let edited = Flow::parse(&text.replace("settings.signOut", "settings.logOut"), None).unwrap();

    assert_eq!(relaid_out.yaml(), flow.yaml());
    assert_ne!(edited.yaml(), flow.yaml());
}
