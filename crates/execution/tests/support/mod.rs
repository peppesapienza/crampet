//! What the tests share: screens to match selectors on, and `FakeDevice`.
// Each test binary uses a part of it.
#![allow(
    dead_code,
    unused_imports,
    reason = "each test binary uses some of the support"
)]

mod fake_device;

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use crampet_device::{ElementNode, ElementRef, Snapshot, Traits};
use crampet_flows::{ElementSelector, SelectorKeys, Template, TextMatch};
use crampet_primitives::{Keyword, Rect, Role, Size};

pub use fake_device::{FakeDevice, FakeElement};

/// A selector with `keys`, which must make one.
pub fn selector(keys: SelectorKeys) -> ElementSelector {
    ElementSelector::new(keys).expect("a valid selector")
}

/// `"literal"`: an exact match. In an `Option` for `SelectorKeys`' fields.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the type `SelectorKeys` has for its fields"
)]
pub fn equals(literal: &str) -> Option<TextMatch> {
    Some(TextMatch::Equals(Template::literal(literal)))
}

/// An exact match of a template with variables.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the type `SelectorKeys` has for its fields"
)]
pub fn equals_template(template: &str) -> Option<TextMatch> {
    Some(TextMatch::Equals(
        Template::new(template).expect("a template"),
    ))
}

pub fn relations(
    pairs: Vec<(crampet_flows::Relation, ElementSelector)>,
) -> BTreeMap<crampet_flows::Relation, ElementSelector> {
    pairs.into_iter().collect()
}

/// A node to build, without a ref yet.
#[derive(Debug, Clone)]
pub struct N {
    pub role: Role,
    pub identifier: Option<String>,
    pub label: Option<String>,
    pub text: Option<String>,
    pub value: Option<String>,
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
            value: None,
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
    pub fn value(mut self, value: &str) -> Self {
        self.value = Some(value.to_owned());
        self
    }

    #[must_use]
    pub fn frame(mut self, frame: Rect) -> Self {
        self.frame = frame;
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
            value: self.value.clone(),
            traits: Traits::ENABLED,
            children,
            ..ElementNode::new(r#ref, self.role, self.role.as_str(), self.frame)
        }
    }
}

/// A screen built from `N`s, numbered in tree order from the application (`e1`), then the
/// system surfaces.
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
        taken_at: SystemTime::now(),
    }
}

/// `Duration` from milliseconds.
pub fn ms(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}
