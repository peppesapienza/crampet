use std::fmt;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::ElementType;

/// Exact-match identity used to re-find an element at action time; the fields are filters, all of which must match.
///
/// A query always carries at least one identity key (`identifier`, `label` or `text`):
/// the type and the index only narrow, and alone would be a positional guess the driver
/// refuses. The builder can't express a keyless query and decoding one fails (`INVALID_ARGS`).
///
/// ```
/// use crampet_driver_api::{ElementQuery, ElementType};
/// ElementQuery::by_identifier("details.close");
/// ElementQuery::by_label("Pay").of_type(ElementType::BUTTON);
/// ElementQuery::by_identifier("row").with_label("Single-use card").at_index(1);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "Fields")]
pub struct ElementQuery {
    /// Echoed from the snapshot node, never invented by the host.
    #[serde(rename = "elementType", skip_serializing_if = "Option::is_none")]
    element_type: Option<ElementType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    identifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    /// Matches the visible text (`title`, or `label` for static text on iOS).
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    /// Zero-based, in tree order.
    #[serde(skip_serializing_if = "Option::is_none")]
    index: Option<i64>,
}

/// The wire shape before the identity-key check.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fields {
    element_type: Option<ElementType>,
    identifier: Option<String>,
    label: Option<String>,
    text: Option<String>,
    index: Option<i64>,
}

impl TryFrom<Fields> for ElementQuery {
    type Error = &'static str;

    fn try_from(fields: Fields) -> Result<Self, Self::Error> {
        Self::from_fields(
            fields.element_type,
            fields.identifier,
            fields.label,
            fields.text,
            fields.index,
        )
        .ok_or("ElementQuery needs identifier, label or text")
    }
}

impl ElementQuery {
    /// Builds a query from a node's optional fields; `None` when `identifier`, `label` and `text`
    /// are all `None`. Only `None` counts as absent: snapshots already turn empty strings into it.
    pub fn from_fields(
        element_type: Option<ElementType>,
        identifier: Option<String>,
        label: Option<String>,
        text: Option<String>,
        index: Option<i64>,
    ) -> Option<Self> {
        if identifier.is_none() && label.is_none() && text.is_none() {
            return None;
        }
        Some(Self {
            element_type,
            identifier,
            label,
            text,
            index,
        })
    }

    fn empty() -> Self {
        Self {
            element_type: None,
            identifier: None,
            label: None,
            text: None,
            index: None,
        }
    }

    // Entry points: each sets an identity key.

    pub fn by_identifier(value: impl Into<String>) -> Self {
        Self::empty().with_identifier(value)
    }

    pub fn by_label(value: impl Into<String>) -> Self {
        Self::empty().with_label(value)
    }

    pub fn by_text(value: impl Into<String>) -> Self {
        Self::empty().with_text(value)
    }

    // Modifiers: each returns a copy.

    #[must_use]
    pub fn with_identifier(mut self, value: impl Into<String>) -> Self {
        self.identifier = Some(value.into());
        self
    }

    #[must_use]
    pub fn with_label(mut self, value: impl Into<String>) -> Self {
        self.label = Some(value.into());
        self
    }

    #[must_use]
    pub fn with_text(mut self, value: impl Into<String>) -> Self {
        self.text = Some(value.into());
        self
    }

    /// Narrows to one element type. Never the whole query.
    #[must_use]
    pub fn of_type(mut self, element_type: ElementType) -> Self {
        self.element_type = Some(element_type);
        self
    }

    /// Picks the n-th match (zero-based, tree order). Never the whole query.
    #[must_use]
    pub fn at_index(mut self, index: i64) -> Self {
        self.index = Some(index);
        self
    }

    pub fn element_type(&self) -> Option<&ElementType> {
        self.element_type.as_ref()
    }

    pub fn identifier(&self) -> Option<&str> {
        self.identifier.as_deref()
    }

    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub fn index(&self) -> Option<i64> {
        self.index
    }
}

/// The set filters, e.g. `type=button label="Pay"` or `identifier="row" index=1`. Strings are
/// quoted and escaped as Swift's `debugDescription` does, so the app's text can't break the line
/// it's quoted in (an agent's error result).
impl fmt::Display for ElementQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts = [
            self.element_type.as_ref().map(|t| format!("type={t}")),
            self.identifier
                .as_ref()
                .map(|v| format!("identifier={}", quoted(v))),
            self.label.as_ref().map(|v| format!("label={}", quoted(v))),
            self.text.as_ref().map(|v| format!("text={}", quoted(v))),
            self.index.map(|i| format!("index={i}")),
        ];
        let set: Vec<String> = parts.into_iter().flatten().collect();
        f.write_str(&set.join(" "))
    }
}

/// Swift's `String.debugDescription`: quotes, `\\ \" \n \r \t \0`, and other control characters
/// as `\u{…}`.
fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            control if control.is_control() => {
                let _ = write!(out, "\\u{{{:x}}}", u32::from(control));
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}
