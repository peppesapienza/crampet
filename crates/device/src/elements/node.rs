use std::fmt;
use std::ops::BitOr;

use crampet_primitives::{Rect, Role};
use serde::{Deserialize, Serialize};

/// Names one element of one snapshot (`e12`). Valid only for the snapshot generation that
/// allocated it: a ref from an older `observe` must not be acted on.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ElementRef(String);

impl ElementRef {
    /// `e<number>`.
    pub fn new(number: usize) -> Self {
        Self(format!("e{number}"))
    }

    pub fn from_raw(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ElementRef {
    fn from(raw: &str) -> Self {
        Self::from_raw(raw)
    }
}

impl fmt::Display for ElementRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// State flags an element reports, encoded as their bits (Swift's `OptionSet`). Hittability isn't
/// one: it depends on what's on top, so the driver decides it at action time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Traits(i64);

impl Traits {
    pub const NONE: Traits = Traits(0);
    pub const ENABLED: Traits = Traits(1 << 0);
    pub const SELECTED: Traits = Traits(1 << 1);
    pub const FOCUSED: Traits = Traits(1 << 2);
    pub const SCROLLABLE: Traits = Traits(1 << 3);
    /// The navigation bar's control that goes back one screen. A platform tags it; its other
    /// buttons (Cancel, Done) don't go back.
    pub const GOES_BACK: Traits = Traits(1 << 4);

    pub fn from_bits(bits: i64) -> Self {
        Self(bits)
    }

    pub fn bits(self) -> i64 {
        self.0
    }

    pub fn contains(self, other: Traits) -> bool {
        self.0 & other.0 == other.0
    }

    #[must_use]
    pub fn union(self, other: Traits) -> Traits {
        Traits(self.0 | other.0)
    }
}

impl Default for Traits {
    fn default() -> Self {
        Self::ENABLED
    }
}

impl BitOr for Traits {
    type Output = Traits;

    fn bitor(self, other: Traits) -> Traits {
        self.union(other)
    }
}

/// One element of a normalised UI tree, the same on every platform (docs/03-domain-model.md).
/// Produced by the platform adapter from its driver's raw tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementNode {
    pub r#ref: ElementRef,
    pub role: Role,
    /// The driver's own type (`toolbarButton`, `android.widget.Button`). Opaque here: only echoed
    /// into queries, so the driver re-finds the exact type (D2).
    pub native_type: String,
    /// iOS `accessibilityIdentifier`, Android `resource-id` / Compose `testTag`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    /// iOS `accessibilityLabel`, Android `content-desc`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// Points, screen coordinates, origin top-left.
    pub frame: Rect,
    pub traits: Traits,
    pub children: Vec<ElementNode>,
}

impl ElementNode {
    /// An enabled leaf with no strings; set the rest with the fields or the `with_` methods.
    pub fn new(r#ref: ElementRef, role: Role, native_type: impl Into<String>, frame: Rect) -> Self {
        Self {
            r#ref,
            role,
            native_type: native_type.into(),
            identifier: None,
            label: None,
            text: None,
            value: None,
            placeholder: None,
            frame,
            traits: Traits::ENABLED,
            children: Vec::new(),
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

    #[must_use]
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    #[must_use]
    pub fn with_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    #[must_use]
    pub fn with_traits(mut self, traits: Traits) -> Self {
        self.traits = traits;
        self
    }

    #[must_use]
    pub fn with_children(mut self, children: Vec<ElementNode>) -> Self {
        self.children = children;
        self
    }
}
