//! Ported from `Tests/DeviceTests/SnapshotRedactionTests.swift`.

use std::time::SystemTime;

use crampet_device::{ElementNode, ElementRef, Snapshot};
use crampet_primitives::{Rect, Role, Size};

#[test]
fn secrets_are_shown_by_name_everywhere_they_appear() {
    let small = Rect::new(0.0, 0.0, 10.0, 10.0);
    let field = ElementNode::new(ElementRef::new(2), Role::TextField, "TextField", small)
        .with_identifier("pin")
        .with_value("pin 1234 then 12345");
    let alert = ElementNode::new(ElementRef::new(3), Role::Alert, "Alert", small)
        .with_label("Wrong PIN 12345");
    let snapshot = Snapshot {
        generation: 7,
        app_id: "app".to_owned(),
        root: ElementNode::new(ElementRef::new(1), Role::Application, "Application", small)
            .with_children(vec![field]),
        system: vec![alert],
        screen: Size::new(10.0, 10.0),
        taken_at: SystemTime::now(),
    };

    let redacted =
        snapshot.redacting_secrets([("PIN", "1234"), ("LONG_PIN", "12345"), ("EMPTY", "")]);

    // The longer secret is replaced whole, not as the shorter one plus a digit.
    assert_eq!(
        redacted.root.children[0].value.as_deref(),
        Some("pin ${secrets.PIN} then ${secrets.LONG_PIN}")
    );
    assert_eq!(redacted.root.children[0].identifier.as_deref(), Some("pin"));
    assert_eq!(
        redacted.system[0].label.as_deref(),
        Some("Wrong PIN ${secrets.LONG_PIN}")
    );
    assert_eq!(redacted.generation, 7);
    assert_eq!(
        snapshot.redacting_secrets(Vec::<(&str, &str)>::new()),
        snapshot
    );

    // Both appear, the alert's in a system surface; empty and absent values never match.
    assert_eq!(
        snapshot.secrets_shown([
            ("LONG_PIN", "12345"),
            ("PIN", "1234"),
            ("EMPTY", ""),
            ("OTHER", "999"),
        ]),
        ["LONG_PIN", "PIN"]
    );
    assert_eq!(
        redacted.secrets_shown([("PIN", "1234"), ("LONG_PIN", "12345")]),
        Vec::<String>::new()
    );
}
