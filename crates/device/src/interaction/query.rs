use std::fmt;
use std::time::Duration;

use crampet_primitives::{Point, Rect};
use serde::{Deserialize, Serialize};

use crate::ElementNode;
use crate::wire::swift_debug_quoted;

/// The identity of one element, re-resolved by the driver at action time. Exact-match
/// attributes, all of them.
///
/// There is always an identity key (`identifier`, `label` or `text`): `native_type` and `index`
/// only narrow, and alone would be a positional guess. `native_type` is echoed from
/// `ElementNode::native_type`, never derived from a `Role`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    native_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identifier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    /// Zero-based among the matches, in tree order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    index: Option<usize>,
}

impl ElementQuery {
    /// `None` when `identifier`, `label` and `text` are all `None`.
    pub fn new(
        native_type: Option<String>,
        identifier: Option<String>,
        label: Option<String>,
        text: Option<String>,
    ) -> Option<Self> {
        (identifier.is_some() || label.is_some() || text.is_some()).then_some(Self {
            native_type,
            identifier,
            label,
            text,
            index: None,
        })
    }

    pub fn identifier(identifier: impl Into<String>) -> Self {
        Self::with_key(Some(identifier.into()), None, None)
    }

    pub fn label(label: impl Into<String>) -> Self {
        Self::with_key(None, Some(label.into()), None)
    }

    pub fn text(text: impl Into<String>) -> Self {
        Self::with_key(None, None, Some(text.into()))
    }

    fn with_key(identifier: Option<String>, label: Option<String>, text: Option<String>) -> Self {
        Self {
            native_type: None,
            identifier,
            label,
            text,
            index: None,
        }
    }

    #[must_use]
    pub fn native_type(mut self, native_type: impl Into<String>) -> Self {
        self.native_type = Some(native_type.into());
        self
    }

    #[must_use]
    pub fn index(mut self, index: usize) -> Self {
        self.index = Some(index);
        self
    }

    pub fn native_type_value(&self) -> Option<&str> {
        self.native_type.as_deref()
    }

    pub fn identifier_value(&self) -> Option<&str> {
        self.identifier.as_deref()
    }

    pub fn label_value(&self) -> Option<&str> {
        self.label.as_deref()
    }

    pub fn text_value(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub fn index_value(&self) -> Option<usize> {
        self.index
    }

    /// Whether `node` has every attribute this query sets (ignoring `index`).
    pub fn matches(&self, node: &ElementNode) -> bool {
        self.native_type
            .as_ref()
            .is_none_or(|native_type| node.native_type == *native_type)
            && (self.identifier.is_none() || node.identifier == self.identifier)
            && (self.label.is_none() || node.label == self.label)
            && (self.text.is_none() || node.text == self.text)
    }
}

/// e.g. `type=button label="Pay" index=1`, strings quoted as Swift's `debugDescription` does.
impl fmt::Display for ElementQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let words: Vec<String> = [
            self.native_type.as_ref().map(|t| format!("type={t}")),
            self.identifier
                .as_deref()
                .map(|i| format!("identifier={}", swift_debug_quoted(i))),
            self.label
                .as_deref()
                .map(|l| format!("label={}", swift_debug_quoted(l))),
            self.text
                .as_deref()
                .map(|t| format!("text={}", swift_debug_quoted(t))),
            self.index.map(|i| format!("index={i}")),
        ]
        .into_iter()
        .flatten()
        .collect();
        f.write_str(&words.join(" "))
    }
}

/// Encoded as Swift's `Codable` encodes the enum: `{"element":{"_0":…,"expectedFrame":…}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "TargetWire", into = "TargetWire")]
pub enum ElementTarget {
    /// The normal case: the driver re-finds the element and refuses if it moved further than
    /// allowed from `expected_frame`.
    Element {
        query: ElementQuery,
        expected_frame: Option<Rect>,
    },
    /// Only for explicit `point` selectors (grade F).
    Point(Point),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum TargetWire {
    Element {
        #[serde(rename = "_0")]
        query: ElementQuery,
        #[serde(
            rename = "expectedFrame",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        expected_frame: Option<Rect>,
    },
    Point {
        #[serde(rename = "_0")]
        point: Point,
    },
}

impl From<TargetWire> for ElementTarget {
    fn from(wire: TargetWire) -> Self {
        match wire {
            TargetWire::Element {
                query,
                expected_frame,
            } => Self::Element {
                query,
                expected_frame,
            },
            TargetWire::Point { point } => Self::Point(point),
        }
    }
}

impl From<ElementTarget> for TargetWire {
    fn from(target: ElementTarget) -> Self {
        match target {
            ElementTarget::Element {
                query,
                expected_frame,
            } => Self::Element {
                query,
                expected_frame,
            },
            ElementTarget::Point(point) => Self::Point { point },
        }
    }
}

/// Encoded as Swift's `Codable` encodes the enum: `{"tap":{}}`, `{"longPress":{"_0":[0,…]}}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "ActionWire", into = "ActionWire")]
pub enum ElementAction {
    Tap,
    DoubleTap,
    LongPress(Duration),
    /// `replace` clears the field first.
    TypeText {
        text: String,
        replace: bool,
    },
    Clear,
    ScrollIntoView,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum ActionWire {
    Tap {},
    DoubleTap {},
    LongPress {
        #[serde(rename = "_0", with = "crate::wire::swift_duration")]
        duration: Duration,
    },
    TypeText {
        #[serde(rename = "_0")]
        text: String,
        replace: bool,
    },
    Clear {},
    ScrollIntoView {},
}

impl From<ActionWire> for ElementAction {
    fn from(wire: ActionWire) -> Self {
        match wire {
            ActionWire::Tap {} => Self::Tap,
            ActionWire::DoubleTap {} => Self::DoubleTap,
            ActionWire::LongPress { duration } => Self::LongPress(duration),
            ActionWire::TypeText { text, replace } => Self::TypeText { text, replace },
            ActionWire::Clear {} => Self::Clear,
            ActionWire::ScrollIntoView {} => Self::ScrollIntoView,
        }
    }
}

impl From<ElementAction> for ActionWire {
    fn from(action: ElementAction) -> Self {
        match action {
            ElementAction::Tap => Self::Tap {},
            ElementAction::DoubleTap => Self::DoubleTap {},
            ElementAction::LongPress(duration) => Self::LongPress { duration },
            ElementAction::TypeText { text, replace } => Self::TypeText { text, replace },
            ElementAction::Clear => Self::Clear {},
            ElementAction::ScrollIntoView => Self::ScrollIntoView {},
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionOutcome {
    pub method: Method,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_frame: Option<Rect>,
    pub matches: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Method {
    /// Through the element API.
    Element,
    /// Tapped the centre of the frame it had just resolved (the API couldn't act).
    CoordinateAtResolvedFrame,
    Point,
}
