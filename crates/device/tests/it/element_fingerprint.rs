//! Element fingerprints.

use std::time::Duration;

use crampet_device::{Ancestor, ElementFingerprint, ElementNode, ElementRef, Snapshot, Traits};
use crampet_device_test_support::{Element, ScriptedDriver, app, session, ui_driver};
use crampet_primitives::error::Code;
use crampet_primitives::{Keyword, Rect, Role};
use std::sync::Arc;

#[test]
fn a_fingerprint_describes_the_element_and_what_its_nested_in() {
    // Given the Pay tab
    let snapshot = pay_screen(2, 1);
    let card = snapshot
        .root
        .pre_order()
        .into_iter()
        .find(|node| node.label.as_deref() == Some("Single-use card"))
        .unwrap();

    // When / Then the button is described with its ancestors
    assert_eq!(
        snapshot.fingerprint(&card.r#ref),
        Some(ElementFingerprint {
            label: Some("Single-use card".to_owned()),
            ancestry: vec![
                Ancestor::new(Role::Cell),
                Ancestor::new(Role::List).with_identifier("tab.pay"),
                Ancestor::new(Role::Window),
            ],
            ..ElementFingerprint::new(Role::Button, card.frame)
        })
    );
}

#[test]
fn a_fingerprint_ignores_what_isnt_the_element() {
    // Given the same screen taken again: other refs, generation and time
    let first = pay_screen(2, 1);
    let again = pay_screen(40, 9);

    // When / Then the fingerprints are the same
    assert!(
        first
            .root
            .pre_order()
            .into_iter()
            .zip(again.root.pre_order())
            .all(|(a, b)| first.fingerprint(&a.r#ref) == again.fingerprint(&b.r#ref))
    );

    // When / Then focus, which comes and goes, doesn't change one
    let field = |traits: Traits| {
        let code = ElementNode::new(
            ElementRef::new(2),
            Role::TextField,
            "TextField",
            Rect::new(20.0, 200.0, 300.0, 44.0),
        )
        .with_identifier("otp.code")
        .with_traits(traits);
        app(vec![code], Vec::new(), 1).fingerprint(&ElementRef::new(2))
    };
    assert_eq!(
        field(Traits::ENABLED),
        field(Traits::ENABLED | Traits::FOCUSED)
    );
}

#[test]
fn every_element_of_a_screen_has_its_own_fingerprint() {
    // Given look-alikes: two rows with the same text differ by frame, and the "Edit" button of
    // each card by the card it's in
    let snapshot = pay_screen(2, 1);
    let elements = snapshot.root.pre_order();

    // When fingerprinting them all
    let fingerprints: Vec<ElementFingerprint> = elements
        .iter()
        .filter_map(|node| snapshot.fingerprint(&node.r#ref))
        .collect();
    // `Rect` holds floats, so no `Hash`: count the distinct ones pairwise.
    let distinct = fingerprints
        .iter()
        .enumerate()
        .filter(|(index, fingerprint)| !fingerprints[..*index].contains(fingerprint))
        .count();

    // Then all differ
    assert_eq!(distinct, elements.len());

    let edits: Vec<&&ElementNode> = elements
        .iter()
        .filter(|node| node.label.as_deref() == Some("Edit"))
        .collect();
    assert_eq!(edits.len(), 2);
    assert_eq!(
        snapshot
            .fingerprint(&edits[0].r#ref)
            .unwrap()
            .ancestry
            .first(),
        Some(&Ancestor::new(Role::Cell).with_label("Visa ending 4242"))
    );
    assert_eq!(
        snapshot
            .fingerprint(&edits[1].r#ref)
            .unwrap()
            .ancestry
            .first(),
        Some(&Ancestor::new(Role::Cell).with_label("Amex ending 1005"))
    );
}

/// `SwiftUI` on iOS 27 nests each alert button in a twin with the same role, label and
/// identifier: one element, which selectors count as the outer one (D21).
#[test]
fn a_nested_twin_is_fingerprinted_as_the_outer_one() {
    // Given an alert button nested in its twin
    let inner = ElementNode::new(
        ElementRef::new(4),
        Role::Button,
        "Button",
        Rect::new(64.0, 424.0, 272.0, 36.0),
    )
    .with_identifier("suc.deleteConfirm")
    .with_label("Delete")
    .with_text("Delete");
    let outer = ElementNode::new(
        ElementRef::new(3),
        Role::Button,
        "Button",
        Rect::new(60.0, 420.0, 280.0, 44.0),
    )
    .with_identifier("suc.deleteConfirm")
    .with_label("Delete")
    .with_children(vec![inner.clone()]);
    let alert = ElementNode::new(
        ElementRef::new(2),
        Role::Alert,
        "Alert",
        Rect::new(40.0, 300.0, 320.0, 200.0),
    )
    .with_label("Delete card?")
    .with_children(vec![outer.clone()]);
    let snapshot = app(vec![alert], Vec::new(), 1);

    // When / Then both give the outer one's fingerprint
    assert_eq!(
        snapshot.fingerprint(&inner.r#ref),
        snapshot.fingerprint(&outer.r#ref)
    );
    assert_eq!(
        snapshot.fingerprint(&inner.r#ref).map(|f| f.frame),
        Some(outer.frame)
    );
}

#[test]
fn a_system_surface_is_marked_and_an_unknown_ref_has_no_fingerprint() {
    // Given a system prompt
    let allow = ElementNode::new(
        ElementRef::new(3),
        Role::Button,
        "Button",
        Rect::new(60.0, 460.0, 280.0, 44.0),
    )
    .with_label("Allow Once");
    let prompt = ElementNode::new(
        ElementRef::new(2),
        Role::Alert,
        "Alert",
        Rect::new(40.0, 300.0, 320.0, 260.0),
    )
    .with_label("Allow “SampleApp” to use your location?")
    .with_children(vec![allow.clone()]);
    let snapshot = app(Vec::new(), vec![prompt.clone()], 1);

    // When fingerprinting its button
    let fingerprint = snapshot.fingerprint(&allow.r#ref).unwrap();

    // Then it's marked as the system's
    assert!(fingerprint.is_system);
    assert_eq!(
        fingerprint.ancestry,
        [Ancestor::new(Role::Alert).with_label(prompt.label.clone().unwrap())]
    );
    assert_eq!(
        snapshot.fingerprint(&prompt.r#ref).map(|f| f.ancestry),
        Some(Vec::new())
    );
    assert_eq!(snapshot.fingerprint(&ElementRef::new(999)), None);
}

#[tokio::test]
async fn a_session_fingerprints_the_latest_screen_system_surfaces_included() {
    // Given an observed screen with a system button
    let continue_button = Element::new(Role::Button, "Button").label("Continue");
    let allow = Element::new(Role::Button, "Button").label("Allow");
    let driver = Arc::new(ScriptedDriver::with_system(
        vec![vec![continue_button]],
        vec![allow],
        0,
    ));
    let session = session(ui_driver(&driver), Duration::from_secs(2));

    let snapshot = session.observe().await.unwrap();

    // When / Then refs of that screen resolve; unlike acting, describing the system's is fine
    let button = &snapshot.root.children[0];
    assert_eq!(
        session.fingerprint(&button.r#ref).ok(),
        snapshot.fingerprint(&button.r#ref)
    );
    assert!(
        session
            .fingerprint(&snapshot.system[0].r#ref)
            .unwrap()
            .is_system
    );

    // When / Then an unknown ref is refused
    let stale = session.fingerprint(&ElementRef::new(999)).unwrap_err();
    assert_eq!(stale.code, Code::InvalidArguments);
}

/// The fixture app's Pay tab with two saved cards, refs numbered from `first_ref` below the
/// application (e1).
fn pay_screen(first_ref: usize, generation: u64) -> Snapshot {
    struct Builder {
        next: usize,
    }
    impl Builder {
        fn node(
            &mut self,
            role: Role,
            strings: (Option<&str>, Option<&str>, Option<&str>),
            y: f64,
            height: f64,
            children: Vec<ElementNode>,
        ) -> ElementNode {
            let r#ref = ElementRef::new(self.next);
            self.next += 1;
            let (identifier, label, text) = strings;
            ElementNode {
                identifier: identifier.map(str::to_owned),
                label: label.map(str::to_owned),
                text: text.map(str::to_owned),
                children,
                ..ElementNode::new(r#ref, role, role.as_str(), Rect::new(0.0, y, 400.0, height))
            }
        }

        // Children are numbered before their parent.
        fn row(&mut self, text: &str, y: f64) -> ElementNode {
            let label = self.node(Role::StaticText, (None, None, Some(text)), y, 44.0, vec![]);
            self.node(Role::Cell, (None, None, None), y, 44.0, vec![label])
        }

        fn card(&mut self, label: &str, y: f64) -> ElementNode {
            let text = self.node(Role::StaticText, (None, None, Some(label)), y, 44.0, vec![]);
            let edit = self.node(Role::Button, (None, Some("Edit"), None), y, 44.0, vec![]);
            self.node(
                Role::Cell,
                (None, Some(label), None),
                y,
                44.0,
                vec![text, edit],
            )
        }
    }
    let mut b = Builder { next: first_ref };
    let rows = vec![
        b.row("Transfer", 100.0),
        b.row("Fees", 144.0),
        b.card("Visa ending 4242", 188.0),
        b.card("Amex ending 1005", 232.0),
        {
            let button = b.node(
                Role::Button,
                (None, Some("Single-use card"), None),
                276.0,
                44.0,
                vec![],
            );
            b.node(Role::Cell, (None, None, None), 276.0, 44.0, vec![button])
        },
        b.row("Fees", 320.0),
    ];
    let list = b.node(
        Role::List,
        (Some("tab.pay"), None, None),
        100.0,
        700.0,
        rows,
    );
    let navigation_bar = b.node(
        Role::NavigationBar,
        (Some("Pay"), None, None),
        0.0,
        100.0,
        vec![],
    );
    let window = b.node(
        Role::Window,
        (None, None, None),
        0.0,
        800.0,
        vec![navigation_bar, list],
    );
    app(vec![window], Vec::new(), generation)
}
