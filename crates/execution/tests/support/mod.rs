//! What the tests share: screens and selectors to match them with, and `FakeDevice`.

mod fake_device;

use std::time::SystemTime;

use crampet_device::{ElementNode, ElementRef, Snapshot, Traits};
use crampet_flows::{ElementSelector, Relation, SelectorKeys, Template, TextMatch};
use crampet_primitives::{Keyword, Rect, Role, Size};

pub use fake_device::{FakeDevice, FakeElement};

/// A selector in the making, e.g. `role(Role::Button).label("Pay")`. Strings are exact matches
/// of a template, so `${vars.X}` in one is a variable.
#[derive(Debug, Clone, Default)]
pub struct Sel(SelectorKeys);

#[expect(
    clippy::unnecessary_wraps,
    reason = "the type `SelectorKeys` has for its fields"
)]
fn equals(template: &str) -> Option<TextMatch> {
    Some(TextMatch::Equals(
        Template::new(template).expect("a template"),
    ))
}

impl Sel {
    pub fn role(mut self, role: Role) -> Self {
        self.0.role = Some(role);
        self
    }

    pub fn id(mut self, identifier: &str) -> Self {
        self.0.identifier = equals(identifier);
        self
    }

    pub fn label(mut self, label: &str) -> Self {
        self.0.label = equals(label);
        self
    }

    pub fn text(mut self, text: &str) -> Self {
        self.0.text = equals(text);
        self
    }

    pub fn text_is(mut self, text: TextMatch) -> Self {
        self.0.text = Some(text);
        self
    }

    pub fn value(mut self, value: &str) -> Self {
        self.0.value = equals(value);
        self
    }

    pub fn index(mut self, index: i64) -> Self {
        self.0.index = Some(index);
        self
    }

    pub fn point(mut self, x: f64, y: f64) -> Self {
        self.0.point = Some(crampet_primitives::Point::new(x, y));
        self
    }

    pub fn related(mut self, relation: Relation, anchor: Sel) -> Self {
        self.0.relations.insert(relation, anchor.into());
        self
    }
}

impl From<Sel> for ElementSelector {
    fn from(selector: Sel) -> Self {
        ElementSelector::new(selector.0).expect("a valid selector")
    }
}

pub fn role(role: Role) -> Sel {
    Sel::default().role(role)
}

pub fn id(identifier: &str) -> Sel {
    Sel::default().id(identifier)
}

pub fn label(label: &str) -> Sel {
    Sel::default().label(label)
}

pub fn text(text: &str) -> Sel {
    Sel::default().text(text)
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
