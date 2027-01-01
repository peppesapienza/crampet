//! The agent view's text is a contract (13 §2): these expected strings don't change.

use std::time::SystemTime;

use crampet_device::agent_view::{Attribute, Content, Line};
use crampet_device::{ElementNode, ElementRef, Snapshot, Traits};
use crampet_primitives::{Keyword, Rect, Role, Size};

/// A node to build, numbered `e1…` in pre-order by `tree()`.
#[derive(Clone)]
struct N {
    role: Role,
    identifier: Option<&'static str>,
    label: Option<&'static str>,
    value: Option<&'static str>,
    placeholder: Option<&'static str>,
    frame: Rect,
    traits: Traits,
    children: Vec<N>,
}

fn n(role: Role) -> N {
    N {
        role,
        identifier: None,
        label: None,
        value: None,
        placeholder: None,
        frame: Rect::new(0.0, 100.0, 300.0, 44.0),
        traits: Traits::ENABLED,
        children: Vec::new(),
    }
}

impl N {
    fn id(mut self, identifier: &'static str) -> Self {
        self.identifier = Some(identifier);
        self
    }

    fn label(mut self, label: &'static str) -> Self {
        self.label = Some(label);
        self
    }

    fn value(mut self, value: &'static str) -> Self {
        self.value = Some(value);
        self
    }

    fn placeholder(mut self, placeholder: &'static str) -> Self {
        self.placeholder = Some(placeholder);
        self
    }

    fn frame(mut self, frame: Rect) -> Self {
        self.frame = frame;
        self
    }

    fn traits(mut self, traits: Traits) -> Self {
        self.traits = traits;
        self
    }

    fn children(mut self, children: Vec<N>) -> Self {
        self.children = children;
        self
    }

    fn tree(&self) -> ElementNode {
        let mut number = 0;
        self.numbered(&mut number)
    }

    /// Several roots numbered as one sequence (the app, then system surfaces).
    fn trees(roots: &[N]) -> Vec<ElementNode> {
        let mut number = 0;
        roots
            .iter()
            .map(|root| root.numbered(&mut number))
            .collect()
    }

    fn numbered(&self, number: &mut usize) -> ElementNode {
        *number += 1;
        let r#ref = ElementRef::new(*number);
        let children = self
            .children
            .iter()
            .map(|child| child.numbered(number))
            .collect();
        let traits = if self.role == Role::List {
            self.traits | Traits::SCROLLABLE
        } else {
            self.traits
        };
        ElementNode {
            identifier: self.identifier.map(str::to_owned),
            label: self.label.map(str::to_owned),
            text: (self.role == Role::StaticText)
                .then(|| self.label.map(str::to_owned))
                .flatten(),
            value: self.value.map(str::to_owned),
            placeholder: self.placeholder.map(str::to_owned),
            traits,
            children,
            ..ElementNode::new(r#ref, self.role, self.role.as_str(), self.frame)
        }
    }
}

fn snapshot(
    root: ElementNode,
    system: Vec<ElementNode>,
    generation: u64,
    app_id: &str,
) -> Snapshot {
    Snapshot {
        generation,
        app_id: app_id.to_owned(),
        root,
        system,
        screen: Size::new(400.0, 800.0),
        taken_at: SystemTime::now(),
    }
}

/// The agent view of `root` on a 400×800 screen, without the header line.
fn view(root: &N) -> String {
    let text = snapshot(root.tree(), Vec::new(), 1, "app")
        .agent_view(false)
        .to_string();
    text.split('\n').skip(1).collect::<Vec<_>>().join("\n")
}

#[test]
fn meaningful_elements_show_with_their_attributes() {
    // Given elements with each kind of attribute
    let view = view(&n(Role::Container).id("tab.home").children(vec![
        n(Role::StaticText).id("home.greeting").label("Welcome back"),
        n(Role::Button).label("Show details"),
        n(Role::TextField).id("signIn.email").placeholder("Email"),
        n(Role::Button).label("Continue").traits(Traits::NONE),
        n(Role::Switch).label("Notifications").value("1"),
        n(Role::Checkbox).label("Remember me").value("0"),
        n(Role::MenuButton).label("Sort"),
    ]));

    // Then one line each
    assert_eq!(
        view,
        r#"e1 [container] id=tab.home
  e2 [staticText] "Welcome back" id=home.greeting
  e3 [button] "Show details"
  e4 [textField] id=signIn.email placeholder="Email"
  e5 [button] "Continue" disabled
  e6 [switch] "Notifications" on
  e7 [checkbox] "Remember me" off
  e8 [menuButton] "Sort""#
    );
}

#[test]
fn anonymous_structure_is_hoisted_and_decoration_dropped() {
    // Given content inside wrappers, bars and icons
    let view =
        view(
            &n(Role::Application)
                .label("SampleApp")
                .children(vec![n(Role::Window).children(vec![
            n(Role::List).id("tab.pay").children(vec![
                n(Role::Cell).children(vec![n(Role::StaticText).label("Transfer")]),
                n(Role::ScrollBar)
                    .label("Vertical scroll bar, 3 pages")
                    .value("0%"),
            ]),
            n(Role::Toolbar).id("Toolbar").label("Toolbar"),
            n(Role::Image),
            n(Role::TabBar).label("Tab Bar").children(vec![
                n(Role::Container).children(vec![
                    n(Role::Tab)
                        .id("house")
                        .label("Home")
                        .traits(Traits::ENABLED | Traits::SELECTED)
                        .children(vec![n(Role::Image).id("house.fill").label("home")]),
                ]),
            ]),
        ])]),
        );

    // Then only what can be named or used is left
    assert_eq!(
        view,
        r#"e3 [list] id=tab.pay scrollable
  e5 [staticText] "Transfer"
e9 [tabBar] "Tab Bar"
  e11 [tab] "Home" id=house selected"#
    );
}

/// `SwiftUI` on iOS 27 nests each alert button in a twin with the same label and identifier:
/// the agent sees it once, and the host still asks the driver for the outer one by index.
#[test]
fn a_nested_twin_shows_once_and_is_asked_for_by_index() {
    // Given an alert whose button is nested in its twin
    let root = n(Role::Alert).label("Delete card?").children(vec![
        n(Role::StaticText).label("Delete card?"),
        n(Role::Button)
            .id("suc.deleteCancel")
            .label("Cancel")
            .children(vec![
                n(Role::Button)
                    .id("suc.deleteCancel")
                    .label("Cancel")
                    .children(vec![n(Role::StaticText).label("Cancel")]),
            ]),
        n(Role::Button).id("suc.deleteConfirm").label("Delete"),
    ]);

    // When / Then the agent sees it once
    assert_eq!(
        view(&root),
        r#"e1 [alert] "Delete card?"
  e3 [button] "Cancel" id=suc.deleteCancel
  e6 [button] "Delete" id=suc.deleteConfirm"#
    );

    // When / Then the host still asks the driver for the outer one
    let snapshot = snapshot(
        n(Role::Application).children(vec![root]).tree(),
        Vec::new(),
        1,
        "app",
    );
    let cancel = snapshot
        .root
        .pre_order()
        .into_iter()
        .find(|node| node.r#ref == ElementRef::new(4))
        .expect("e4");
    assert_eq!(
        snapshot.query(cancel).and_then(|query| query.index_value()),
        Some(0)
    );
}

#[test]
fn a_text_that_repeats_its_parent_is_dropped() {
    // Given a title repeated as text
    let view = view(&n(Role::NavigationBar).id("Sign in").children(vec![
        n(Role::Button).id("BackButton").label("Back"),
        n(Role::StaticText).label("Sign in"),
    ]));

    // Then it shows once
    assert_eq!(
        view,
        r#"e1 [navigationBar] id="Sign in"
  e2 [button] "Back" id=BackButton"#
    );
}

#[test]
fn lines_are_exposed_as_values_with_offscreen_ones_on_request() {
    // Given a form with a row below the screen
    let root = n(Role::Container)
        .id("form")
        .children(vec![
            n(Role::Button).label("Continue").traits(Traits::NONE),
            n(Role::Toolbar).id("Toolbar").label("Toolbar"),
            n(Role::StaticText)
                .label("Below")
                .frame(Rect::new(0.0, 2000.0, 100.0, 40.0)),
        ])
        .tree();
    let snapshot = snapshot(root, Vec::new(), 1, "app");

    // When / Then the view counts it, or lists it when asked
    assert_eq!(
        snapshot.agent_view(false).app,
        vec![
            Line::new(
                0,
                Content::Element {
                    r#ref: ElementRef::new(1),
                    role: Role::Container,
                    name: None,
                    attributes: vec![Attribute::Id("form".to_owned())],
                }
            ),
            Line::new(
                1,
                Content::Element {
                    r#ref: ElementRef::new(2),
                    role: Role::Button,
                    name: Some("Continue".to_owned()),
                    attributes: vec![Attribute::Disabled],
                }
            ),
            Line::new(1, Content::Offscreen { count: 1 }),
        ]
    );
    assert_eq!(snapshot.agent_view(true).app.len(), 3);
}

#[test]
fn the_screen_title_is_kept_but_not_empty_bars() {
    // Given a titled navigation bar and empty bars
    let view = view(&n(Role::Container).children(vec![
        n(Role::NavigationBar)
            .id("Pay")
            .children(vec![n(Role::StaticText).label("Pay")]),
        n(Role::Toolbar).id("Toolbar").label("Toolbar"),
        n(Role::TabBar).label("Tab Bar"),
    ]));

    // Then only the title is left
    assert_eq!(view, "e2 [navigationBar] id=Pay");
}

#[test]
fn offscreen_elements_are_counted_and_the_keyboard_collapsed() {
    // Given a list with rows below the screen, and a keyboard
    let view = view(&n(Role::List).children(vec![
        n(Role::StaticText).label("Visible"),
        n(Role::StaticText)
            .label("Below")
            .frame(Rect::new(0.0, 2000.0, 100.0, 40.0)),
        n(Role::Button)
            .label("Further")
            .frame(Rect::new(0.0, 3000.0, 100.0, 40.0)),
        n(Role::Keyboard).children(vec![n(Role::Button).label("q")]),
    ]));

    // Then they take a line each
    assert_eq!(
        view,
        r#"e1 [list] scrollable
  e2 [staticText] "Visible"
  e5 [keyboard]
  (+2 offscreen)"#
    );
}

#[test]
fn screen_text_is_quoted_so_it_cant_break_the_tree() {
    // Given a label that looks like a line of the tree
    let view = view(
        &n(Role::StaticText)
            .id("odd id")
            .label("Line 1\n\"e9 [button] Pay\" \\ end"),
    );

    // Then it stays one quoted string
    assert_eq!(
        view,
        r#"e1 [staticText] "Line 1\n\"e9 [button] Pay\" \\ end" id="odd id""#
    );
}

#[test]
fn system_surfaces_are_listed_after_the_app() {
    // Given an app under a system alert
    let nodes = N::trees(&[
        n(Role::Button).label("Pay"),
        n(Role::Alert)
            .label("Save Password?")
            .children(vec![n(Role::Button).label("Not Now")]),
    ]);
    let snapshot = snapshot(nodes[0].clone(), vec![nodes[1].clone()], 7, "dev.example");

    // When rendering it
    let text = snapshot.agent_view(false).to_string();

    // Then the header names the app, and the alert follows
    assert_eq!(
        text.split('\n').skip(1).collect::<Vec<_>>(),
        [
            r#"e1 [button] "Pay""#,
            "system:",
            r#"  e2 [alert] "Save Password?""#,
            r#"    e3 [button] "Not Now""#,
        ]
    );
    assert!(text.starts_with("Screen of dev.example, snapshot 7."));
}

/// Text the cases above don't reach (cutting at 120 grapheme clusters,
/// non-ASCII control characters, a non-ASCII identifier, a long identifier), against what the
/// Swift build printed for the same snapshot (`fixtures/agent-view-text.txt`).
#[test]
fn long_and_control_text_is_cut_and_escaped_as_the_swift_build_does() {
    // Given text past the limit, with controls and non-ASCII
    let long = "👍🏽".repeat(118) + "🇮🇹é";
    let frame = Rect::new(0.0, 0.0, 10.0, 10.0);
    let children = vec![
        ElementNode::new(ElementRef::new(2), Role::StaticText, "StaticText", frame)
            .with_label(long.clone())
            .with_text(long),
        ElementNode::new(ElementRef::new(3), Role::Button, "Button", frame)
            .with_identifier("dé.x/y:z")
            .with_label("a\u{85}b\u{7}c\rd"),
        ElementNode::new(ElementRef::new(4), Role::Button, "Button", frame)
            .with_identifier("a".repeat(121))
            .with_label("x".repeat(120)),
    ];
    let root = ElementNode::new(
        ElementRef::new(1),
        Role::Application,
        "Application",
        Rect::new(0.0, 0.0, 400.0, 800.0),
    )
    .with_children(children);
    let snapshot = snapshot(root, Vec::new(), 3, "dev.example");

    // When / Then it renders as recorded
    assert_eq!(
        format!("{}\n", snapshot.agent_view(false)),
        include_str!("../fixtures/agent-view-text.txt")
    );
}
