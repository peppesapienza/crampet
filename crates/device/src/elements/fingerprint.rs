use crampet_primitives::{Rect, Role};
use serde::{Deserialize, Serialize};

use crate::{ElementNode, ElementRef, Snapshot};

/// What one element of a snapshot is and where it sits, captured when it's acted on: the record
/// `InteractionTrace` keeps of each action's target, from which synthesis picks selectors.
///
/// Only what describes the element on screen: no ref, generation or time, nor state that changes
/// between snapshots of the same screen (traits) or that a selector can't name (`native_type`,
/// `placeholder`). So the same element on an unchanged screen has an equal fingerprint, and
/// look-alikes differ by frame and ancestry. Equality is exact; whether a moved element is still
/// the same is the consumer's call (`SessionRefs` uses a drift tolerance).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementFingerprint {
    pub role: Role,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Points, screen coordinates, as captured.
    pub frame: Rect,
    /// Whether it's on a system surface (an alert, a prompt, the keyboard) rather than in the app.
    pub is_system: bool,
    /// The elements it's nested in, nearest first: up to the application, which is left out, or
    /// to the system surface's root. An element nested in its twin is that twin (D21), as
    /// selectors count it: the outer one.
    pub ancestry: Vec<Ancestor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ancestor {
    pub role: Role,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl Ancestor {
    /// An ancestor with no strings; set them with the fields.
    pub fn new(role: Role) -> Self {
        Self {
            role,
            identifier: None,
            label: None,
            text: None,
        }
    }

    #[must_use]
    pub fn with_identifier(mut self, identifier: impl Into<String>) -> Self {
        self.identifier = Some(identifier.into());
        self
    }

    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }
}

impl From<&ElementNode> for Ancestor {
    fn from(node: &ElementNode) -> Self {
        Self {
            role: node.role,
            identifier: node.identifier.clone(),
            label: node.label.clone(),
            text: node.text.clone(),
        }
    }
}

impl ElementFingerprint {
    /// A fingerprint with no strings, in the app and with no ancestry; set the rest with the
    /// fields.
    pub fn new(role: Role, frame: Rect) -> Self {
        Self {
            role,
            identifier: None,
            label: None,
            text: None,
            value: None,
            frame,
            is_system: false,
            ancestry: Vec::new(),
        }
    }

    /// The fingerprint of `path[0]`, given `path`: the node and those it's nested in, nearest
    /// first.
    pub(crate) fn from_path(path: &[&ElementNode], is_system: bool) -> Self {
        // A node nested in its twin is one element with it, counted as the outer one (D21).
        let nodes: Vec<&ElementNode> = path
            .windows(2)
            .filter(|pair| !pair[0].is_twin_of(pair[1]))
            .map(|pair| pair[0])
            .chain(path.last().copied())
            .collect();
        let node = nodes[0];
        Self {
            role: node.role,
            identifier: node.identifier.clone(),
            label: node.label.clone(),
            text: node.text.clone(),
            value: node.value.clone(),
            frame: node.frame,
            is_system,
            ancestry: nodes[1..]
                .iter()
                .map(|node| Ancestor::from(*node))
                .collect(),
        }
    }
}

impl Snapshot {
    /// The fingerprint of the element `ref`; `None` when it isn't in this snapshot. Its strings
    /// are this snapshot's: fingerprint a snapshot from `redacting_secrets` when a secret may have
    /// been typed (boundary 7).
    pub fn fingerprint(&self, r#ref: &ElementRef) -> Option<ElementFingerprint> {
        self.path(r#ref)
            .map(|path| ElementFingerprint::from_path(&path.nodes, path.is_system))
    }
}
