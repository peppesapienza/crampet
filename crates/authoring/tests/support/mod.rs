//! What the tests share: screens to trace actions on, and a draft's steps.
// Each test binary uses a part of it.
#![allow(dead_code, reason = "each test binary uses some of the support")]

pub mod session;

use std::time::SystemTime;

use crampet_device::trace::{Action, Entry, Kind, Outcome, Target};
use crampet_device::{ElementNode, ElementRef, Snapshot, Traits};
use crampet_primitives::{Keyword, Rect, Role, Size};

/// A node to build, without a ref yet.
#[derive(Debug, Clone)]
pub struct N {
    pub role: Role,
    pub identifier: Option<String>,
    pub label: Option<String>,
    pub text: Option<String>,
    pub frame: Rect,
    pub children: Vec<N>,
}

impl N {
    pub fn new(role: Role) -> Self {
        Self {
            role,
            identifier: None,
            label: None,
            text: None,
            frame: Rect::new(0.0, 100.0, 300.0, 44.0),
            children: Vec::new(),
        }
    }

    #[must_use]
    pub fn id(mut self, identifier: &str) -> Self {
        self.identifier = Some(identifier.to_owned());
        self
    }

    #[must_use]
    pub fn label(mut self, label: &str) -> Self {
        self.label = Some(label.to_owned());
        self
    }

    #[must_use]
    pub fn text(mut self, text: &str) -> Self {
        self.text = Some(text.to_owned());
        self
    }

    #[must_use]
    pub fn frame(mut self, x: f64, y: f64, width: f64, height: f64) -> Self {
        self.frame = Rect::new(x, y, width, height);
        self
    }

    #[must_use]
    pub fn children(mut self, children: Vec<N>) -> Self {
        self.children = children;
        self
    }

    fn tree(&self, number: &mut usize) -> ElementNode {
        *number += 1;
        let r#ref = ElementRef::new(*number);
        let children = self
            .children
            .iter()
            .map(|child| child.tree(number))
            .collect();
        ElementNode {
            identifier: self.identifier.clone(),
            label: self.label.clone(),
            text: self.text.clone(),
            traits: Traits::ENABLED,
            children,
            ..ElementNode::new(r#ref, self.role, self.role.as_str(), self.frame)
        }
    }
}

/// A screen built from `N`s, numbered in tree order from the application (`e1`).
pub fn screen(elements: Vec<N>) -> Snapshot {
    screen_with(
        &N::new(Role::Application)
            .label("SampleApp")
            .children(elements),
        &[],
    )
}

pub fn screen_with(root: &N, system: &[N]) -> Snapshot {
    let mut number = 0;
    let root = root.tree(&mut number);
    let system = system
        .iter()
        .map(|surface| surface.tree(&mut number))
        .collect();
    Snapshot {
        generation: 1,
        app_id: "app".to_owned(),
        root,
        system,
        screen: Size::new(400.0, 800.0),
        taken_at: SystemTime::UNIX_EPOCH,
    }
}

/// The element `ref` of `screen`, as a trace keeps it.
pub fn target(screen: &Snapshot, r#ref: &str) -> Target {
    Target::of(&ElementRef::from(r#ref), screen.clone()).expect("the screen has the element")
}

/// An action entry, on the element `ref` of `screen` when there is one.
pub fn act(kind: Kind, on: Option<(&Snapshot, &str)>, outcome: Outcome) -> Entry {
    let target = on.map(|(screen, r#ref)| target(screen, r#ref));
    Entry::Action(Action::new(SystemTime::now(), kind, target, outcome).expect("a valid action"))
}

/// A changed action on the element `ref` of `screen`.
pub fn on(kind: Kind, screen: &Snapshot, r#ref: &str) -> Entry {
    act(kind, Some((screen, r#ref)), Outcome::Changed)
}

/// A changed action with no element.
pub fn bare(kind: Kind) -> Entry {
    act(kind, None, Outcome::Changed)
}

/// From `steps:` on: the part a test about steps checks.
pub fn steps(yaml: &str) -> &str {
    yaml.find("steps:\n").map_or(yaml, |start| &yaml[start..])
}
