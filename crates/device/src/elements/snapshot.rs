use std::time::SystemTime;

use crampet_primitives::{Rect, Role, Size};
use serde::{Deserialize, Serialize};

use crate::{ElementNode, ElementQuery, ElementRef, Traits};

/// The screen at one moment: the app's tree plus system surfaces over it. `generation` scopes the
/// refs inside, so an action can tell a ref from an older snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub generation: u64,
    #[serde(rename = "appID")]
    pub app_id: String,
    pub root: ElementNode,
    /// Alerts, permission prompts and the keyboard, drawn over the app by the system.
    pub system: Vec<ElementNode>,
    /// Points, in the current orientation.
    pub screen: Size,
    #[serde(with = "crate::wire::iso8601")]
    pub taken_at: SystemTime,
}

/// A node and those it's nested in, nearest first, with whether it's on a system surface.
pub(crate) struct Path<'a> {
    pub nodes: Vec<&'a ElementNode>,
    pub is_system: bool,
}

impl Snapshot {
    /// The node with `ref` and whether it's on a system surface (an alert, a prompt, the keyboard)
    /// rather than in the app.
    pub fn element(&self, r#ref: &ElementRef) -> Option<(&ElementNode, bool)> {
        self.path(r#ref).map(|path| (path.nodes[0], path.is_system))
    }

    /// The node with `ref` and the nodes it's nested in, nearest first: up to the application,
    /// which is no one's ancestor and so is left out, or to the system surface's root.
    pub(crate) fn path(&self, r#ref: &ElementRef) -> Option<Path<'_>> {
        if let Some(mut nodes) = self.root.path(r#ref) {
            if nodes.len() > 1 {
                nodes.pop();
            }
            return Some(Path {
                nodes,
                is_system: false,
            });
        }
        self.system
            .iter()
            .find_map(|surface| surface.path(r#ref))
            .map(|nodes| Path {
                nodes,
                is_system: true,
            })
    }

    /// The identity query the driver will resolve to exactly `node`: its identifier, else its
    /// native type with the label, else with the text, plus an index only when other app
    /// elements match the same query. `None` when it has none of the three, so it can't be acted
    /// on by identity.
    pub fn query(&self, node: &ElementNode) -> Option<ElementQuery> {
        let native_type = || Some(node.native_type.clone());
        let candidates = [
            node.identifier.as_ref().and_then(|identifier| {
                ElementQuery::new(None, Some(identifier.clone()), None, None)
            }),
            node.identifier.as_ref().and_then(|identifier| {
                node.label.as_ref().and_then(|label| {
                    ElementQuery::new(
                        native_type(),
                        Some(identifier.clone()),
                        Some(label.clone()),
                        None,
                    )
                })
            }),
            node.label.as_ref().and_then(|label| {
                ElementQuery::new(native_type(), None, Some(label.clone()), None)
            }),
            node.text
                .as_ref()
                .and_then(|text| ElementQuery::new(native_type(), None, None, Some(text.clone()))),
        ];
        // The driver searches the app's descendants, in tree order.
        let elements: Vec<&ElementNode> = self
            .root
            .children
            .iter()
            .flat_map(ElementNode::pre_order)
            .collect();
        let mut fallback = None;
        for query in candidates.into_iter().flatten() {
            let matches: Vec<&&ElementNode> = elements
                .iter()
                .filter(|element| query.matches(element))
                .collect();
            if matches.len() == 1 {
                return Some(query);
            }
            if fallback.is_none()
                && let Some(position) = matches.iter().position(|m| m.r#ref == node.r#ref)
            {
                fallback = Some(query.index(position));
            }
        }
        fallback
    }

    /// The navigation bar's back button, as the platform tagged it.
    pub fn back_button(&self) -> Option<&ElementNode> {
        self.root
            .first(&|node| node.traits.contains(Traits::GOES_BACK))
    }

    /// Whether an element on screen, the app's or a system surface's, has `text` as one of the
    /// texts an agent reads off it (`ElementNode::texts`).
    pub fn shows_text(&self, text: &str) -> bool {
        self.element_showing(text).is_some()
    }

    /// The first element, in pre-order and the app's before a system surface's, that
    /// `shows_text` finds `text` on.
    pub fn element_showing(&self, text: &str) -> Option<&ElementNode> {
        let screen = Rect::from(self.screen);
        std::iter::once(&self.root)
            .chain(&self.system)
            .find_map(|surface| {
                surface
                    .first(&|node| node.texts().contains(&text) && node.frame.intersects(&screen))
            })
    }

    /// Whether the element `ref` names is on the screen: in the snapshot and not scrolled out of
    /// view.
    pub fn shows(&self, r#ref: &ElementRef) -> bool {
        self.element(r#ref)
            .is_some_and(|(node, _)| node.frame.intersects(&Rect::from(self.screen)))
    }

    /// Whether `other` shows the same thing: the same elements and attributes, refs and generation
    /// aside. `ignoring_layout` also sets aside frames and the keyboard's keys, so only whether a
    /// keyboard shows counts: what the app shows, not where. A keyboard coming back from minimized
    /// moves the whole layout without the app doing anything (#149).
    pub fn same_content(&self, other: &Snapshot, ignoring_layout: bool) -> bool {
        self.root.same_content(&other.root, ignoring_layout)
            && self.same_system_surfaces(other, ignoring_layout)
    }

    /// `same_content` for the system surfaces alone, for comparing with a snapshot taken without
    /// them.
    pub(crate) fn same_system_surfaces(&self, other: &Snapshot, ignoring_layout: bool) -> bool {
        self.system.len() == other.system.len()
            && self
                .system
                .iter()
                .zip(&other.system)
                .all(|(a, b)| a.same_content(b, ignoring_layout))
    }
}

impl ElementNode {
    /// This node and its descendants, parents first.
    pub fn pre_order(&self) -> Vec<&ElementNode> {
        let mut nodes = vec![self];
        for child in &self.children {
            nodes.extend(child.pre_order());
        }
        nodes
    }

    /// What it shows as text, for `assertText`: its text, else its value (a field's contents),
    /// else its label.
    pub fn shown_text(&self) -> Option<&str> {
        self.text
            .as_deref()
            .or(self.value.as_deref())
            .or(self.label.as_deref())
    }

    /// Every text it carries, for finding it by what an agent read: `shown_text` is the one of
    /// them that counts when a flow asserts.
    pub(crate) fn texts(&self) -> Vec<&str> {
        [&self.text, &self.label, &self.value]
            .into_iter()
            .filter_map(|text| text.as_deref())
            .collect()
    }

    /// The first node in pre-order, this one included, that satisfies `predicate`; it stops there
    /// instead of flattening the tree like `pre_order`.
    pub fn first(&self, predicate: &dyn Fn(&ElementNode) -> bool) -> Option<&ElementNode> {
        if predicate(self) {
            return Some(self);
        }
        self.children
            .iter()
            .find_map(|child| child.first(predicate))
    }

    /// Whether it's the same element to a user as `parent`, the node it's nested in: named, with
    /// the same role, identifier and label. `SwiftUI` nests each alert button in such a twin on
    /// iOS 27; the tree keeps both because the driver's queries see both, but agents and
    /// selectors see one (D21).
    pub fn is_twin_of(&self, parent: &ElementNode) -> bool {
        (self.identifier.is_some() || self.label.is_some())
            && self.role == parent.role
            && self.identifier == parent.identifier
            && self.label == parent.label
    }

    /// Whether it only repeats the name of `parent`, the node it's nested in: a static text
    /// without an identifier whose label (else text) is one of the parent's names, as
    /// `SwiftUI` puts a button's title inside it. Agents and selectors count it once, as the parent (D21).
    pub fn repeats_name_of(&self, parent: &ElementNode) -> bool {
        if self.role != Role::StaticText || self.identifier.is_some() {
            return false;
        }
        let Some(name) = [&self.label, &self.text]
            .into_iter()
            .filter_map(Option::as_deref)
            .find(|name| !name.is_empty())
        else {
            return false;
        };
        [&parent.label, &parent.text, &parent.identifier]
            .into_iter()
            .any(|parent_name| parent_name.as_deref() == Some(name))
    }

    /// The node with `ref` and the nodes from it up to this one, nearest first; `None` when it
    /// isn't in this subtree.
    fn path(&self, r#ref: &ElementRef) -> Option<Vec<&ElementNode>> {
        if self.r#ref == *r#ref {
            return Some(vec![self]);
        }
        self.children.iter().find_map(|child| {
            child.path(r#ref).map(|mut path| {
                path.push(self);
                path
            })
        })
    }

    pub(crate) fn same_content(&self, other: &ElementNode, ignoring_layout: bool) -> bool {
        if ignoring_layout && self.role == Role::Keyboard {
            return other.role == Role::Keyboard;
        }
        self.role == other.role
            && self.native_type == other.native_type
            && self.identifier == other.identifier
            && self.label == other.label
            && self.text == other.text
            && self.value == other.value
            && self.placeholder == other.placeholder
            && (ignoring_layout || self.frame == other.frame)
            && self.traits == other.traits
            && self.children.len() == other.children.len()
            && self
                .children
                .iter()
                .zip(&other.children)
                .all(|(a, b)| a.same_content(b, ignoring_layout))
    }
}
