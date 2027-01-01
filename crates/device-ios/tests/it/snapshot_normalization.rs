//! driver-client's normalisation with iOS's rules.
#![cfg(target_os = "macos")]

use std::time::SystemTime;

use crampet_device::{ElementRef, Snapshot, Traits};
use crampet_device_ios::IosRules;
use crampet_driver_api::{ElementType, Orientation, RawNode, RawSnapshot};
use crampet_driver_client::SnapshotRules;
use crampet_primitives::{Rect, Role, Size};

fn normalize(app: RawNode, system: Vec<RawNode>) -> Snapshot {
    let raw = RawSnapshot {
        app,
        system,
        screen: Size::new(402.0, 874.0),
        orientation: Orientation::Portrait,
        duration_ms: 10,
    };
    IosRules.snapshot(&raw, 1, "app", SystemTime::now())
}

fn node(element_type: ElementType) -> RawNode {
    RawNode::new(element_type, Rect::new(0.0, 0.0, 100.0, 44.0))
}

/// Builder-style setters for the tests' raw nodes.
trait Building {
    fn identifier(self, value: &str) -> Self;
    fn label(self, value: &str) -> Self;
    fn value(self, value: &str) -> Self;
    fn frame(self, frame: Rect) -> Self;
    fn children(self, children: Vec<RawNode>) -> Self;
}

impl Building for RawNode {
    fn identifier(mut self, value: &str) -> Self {
        self.identifier = Some(value.into());
        self
    }

    fn label(mut self, value: &str) -> Self {
        self.label = Some(value.into());
        self
    }

    fn value(mut self, value: &str) -> Self {
        self.value = Some(value.into());
        self
    }

    fn frame(mut self, frame: Rect) -> Self {
        self.frame = frame;
        self
    }

    fn children(mut self, children: Vec<RawNode>) -> Self {
        self.children = children;
        self
    }
}

#[test]
fn refs_are_numbered_in_pre_order_across_app_and_system() {
    // Given a nested app tree and a system alert
    let app = node(ElementType::APPLICATION).children(vec![
        node(ElementType::BUTTON)
            .label("A")
            .children(vec![node(ElementType::STATIC_TEXT).label("A")]),
    ]);
    let system = vec![node(ElementType::ALERT).label("Save Password?")];

    // When they're normalised
    let snapshot = normalize(app, system);

    // Then the app is numbered first, then the system surfaces
    assert_eq!(snapshot.root.r#ref, ElementRef::new(1));
    assert_eq!(snapshot.root.children[0].r#ref, ElementRef::new(2));
    assert_eq!(
        snapshot.root.children[0].children[0].r#ref,
        ElementRef::new(3)
    );
    assert_eq!(snapshot.system[0].r#ref, ElementRef::new(4));
    assert_eq!(snapshot.system[0].role, Role::Alert);
    assert_eq!(snapshot.screen, Size::new(402.0, 874.0));
}

#[test]
fn attributes_are_mapped_and_empty_ones_dropped() {
    // Given a disabled-looking toolbar button with empty strings, as XCTest reports what's missing
    let raw = RawNode {
        identifier: Some(String::new()),
        label: Some("Done".into()),
        title: Some(String::new()),
        value: Some(String::new()),
        placeholder: Some(String::new()),
        is_enabled: false,
        is_selected: true,
        has_focus: true,
        ..node(ElementType::TOOLBAR_BUTTON)
    };

    // When it's normalised
    let button = normalize(raw, Vec::new()).root;

    // Then the native type is kept and the empty attributes are gone
    assert_eq!(button.role, Role::Button);
    assert_eq!(button.native_type, "toolbarButton");
    assert_eq!(button.identifier, None);
    assert_eq!(button.label.as_deref(), Some("Done"));
    assert!(button.text.is_none() && button.value.is_none() && button.placeholder.is_none());
    assert_eq!(button.traits, Traits::SELECTED | Traits::FOCUSED);

    // When a static text and a list are normalised
    let text = normalize(
        node(ElementType::STATIC_TEXT).label("Welcome back"),
        Vec::new(),
    )
    .root;
    let list = normalize(node(ElementType::COLLECTION_VIEW), Vec::new()).root;

    // Then the text comes from the label, and the list scrolls
    assert_eq!(text.text.as_deref(), Some("Welcome back"));
    assert_eq!(list.traits, Traits::ENABLED | Traits::SCROLLABLE);
}

#[test]
fn element_types_share_a_role_unless_they_behave_differently() {
    // Given element types, one of another platform
    let roles = [
        (ElementType::TOOLBAR_BUTTON, Role::Button),
        (ElementType::MENU_BUTTON, Role::MenuButton),
        (ElementType::POP_UP_BUTTON, Role::MenuButton),
        (ElementType::DISCLOSURE_TRIANGLE, Role::Disclosure),
        (ElementType::RADIO_BUTTON, Role::Radio),
        (ElementType::CHECK_BOX, Role::Checkbox),
        (ElementType::TOGGLE, Role::Switch),
        (ElementType::OTHER, Role::Container),
        (ElementType::new("android.widget.Spinner"), Role::Unknown),
    ];
    for (element_type, role) in roles {
        let name = element_type.to_string();

        // When / Then each takes its role
        assert_eq!(
            normalize(node(element_type), Vec::new()).root.role,
            role,
            "{name}"
        );
    }
}

#[test]
fn a_button_in_a_tab_bar_is_a_tab() {
    // Given a button nested in a tab bar, and one outside
    let outside = node(ElementType::BUTTON).label("Home");

    // When both are normalised
    let tab_bar = normalize(
        node(ElementType::TAB_BAR).children(vec![node(ElementType::OTHER).children(vec![
            node(ElementType::BUTTON).identifier("house").label("Home"),
        ])]),
        Vec::new(),
    )
    .root;
    let outside = normalize(outside, Vec::new()).root;

    // Then only the one in the bar is a tab
    assert_eq!(tab_bar.children[0].children[0].role, Role::Tab);
    assert_eq!(outside.role, Role::Button);
}

#[test]
fn only_the_navigation_bars_labelled_back_button_goes_back() {
    // Given a bar with a back button, another button and the unlabelled one iOS leaves for a
    // moment after a pop, and a back button outside any bar
    let outside = node(ElementType::BUTTON).identifier("BackButton");

    // When they're normalised
    let bar = normalize(
        node(ElementType::NAVIGATION_BAR).children(vec![
            node(ElementType::BUTTON)
                .identifier("BackButton")
                .label("Home"),
            node(ElementType::BUTTON)
                .identifier("Cancel")
                .label("Cancel"),
            node(ElementType::BUTTON).identifier("BackButton"),
        ]),
        Vec::new(),
    )
    .root;
    let outside = normalize(outside, Vec::new()).root;

    // Then only the first goes back
    let goes_back: Vec<bool> = bar
        .children
        .iter()
        .chain([&outside])
        .map(|button| button.traits.contains(Traits::GOES_BACK))
        .collect();
    assert_eq!(goes_back, [true, false, false, false]);
}

#[test]
fn a_scroll_indicator_is_recognised_by_its_shape() {
    // Given the fixture's Pay tab: the list runs under the bars, the indicator only along the
    // content between them, among look-alikes
    let list_frame = Rect::new(0.0, 0.0, 402.0, 874.0);

    // When it's normalised
    let list = normalize(
        node(ElementType::COLLECTION_VIEW)
            .frame(list_frame)
            .children(vec![
                node(ElementType::OTHER)
                    .label("Vertical scroll bar, 3 pages")
                    .value("0%")
                    .frame(Rect::new(369.0, 116.0, 30.0, 675.0))
                    .children(vec![node(ElementType::OTHER)]),
                node(ElementType::OTHER)
                    .label("Section index")
                    .frame(Rect::new(380.0, 116.0, 22.0, 675.0))
                    .children(vec![
                        node(ElementType::BUTTON).label("A"),
                        node(ElementType::BUTTON).label("B"),
                    ]),
                node(ElementType::OTHER)
                    .label("Banner")
                    .frame(Rect::new(0.0, 116.0, 402.0, 60.0)),
                node(ElementType::OTHER)
                    .label("Divider")
                    .frame(Rect::new(200.0, 116.0, 1.0, 675.0)),
                node(ElementType::OTHER)
                    .identifier("sidebar")
                    .label("Index")
                    .frame(Rect::new(380.0, 116.0, 22.0, 675.0)),
            ]),
        Vec::new(),
    )
    .root;

    // Then only the indicator is a scroll bar
    let roles: Vec<Role> = list.children.iter().map(|child| child.role).collect();
    assert_eq!(
        roles,
        [
            Role::ScrollBar,
            Role::Container,
            Role::Container,
            Role::Container,
            Role::Container
        ]
    );
}
