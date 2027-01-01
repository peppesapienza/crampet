//! The canonical form the writer gives a flow.

use crate::support;

use crampet_flows::Flow;
use support::sign_in_text;

#[test]
fn any_layout_is_written_in_the_canonical_one() {
    // Given a flow laid out by hand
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

    // When / Then it's written in the canonical form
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

    // And reads back as the same flow
    assert_eq!(Flow::parse(&messy.yaml(), None).unwrap(), messy);
}

/// A heal proposal is superseded when its base flow's canonical text differs from the current
/// one (D23), so layout must not change the text and content must.
#[test]
fn the_canonical_text_changes_with_content_and_not_with_layout() {
    // Given a flow, the same one laid out differently and an edited one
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

    // When / Then only the edit changes the text
    assert_eq!(relaid_out.yaml(), flow.yaml());
    assert_ne!(edited.yaml(), flow.yaml());
}
