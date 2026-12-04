//! A composed YAML file: Yams' `Node`, with what the strict reader and its errors need (marks,
//! scalar styles, resolved tags) and whether a collection was written in flow style.

use crate::scalar;

/// Where a node starts: line and column from 1, the column counted in Unicode scalars, as
/// libyaml (and so Yams) counts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub kind: NodeKind,
    /// `None` for a node built from a [`crate::Value`], which has no lines.
    pub mark: Option<Mark>,
    /// The explicit tag, if the file wrote one (`!!str`), as its full name.
    pub tag: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    Scalar {
        text: String,
        style: ScalarStyle,
    },
    /// `flow`: written `[a, b]` rather than as `- ` lines.
    Sequence {
        items: Vec<Node>,
        flow: bool,
    },
    /// `flow`: written `{ a: 1 }` rather than as `key:` lines. Pairs keep the file's order.
    Mapping {
        pairs: Vec<(Node, Node)>,
        flow: bool,
    },
}

/// `Any` is a scalar built in code, which resolves like a plain one (Yams' `.any`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalarStyle {
    Any,
    Plain,
    SingleQuoted,
    DoubleQuoted,
    Literal,
    Folded,
}

/// A node's resolved tag: its explicit tag, else what Yams' default resolver (YAML 1.1 style:
/// `yes` is a bool, `0o17` an int) makes of a plain scalar. Quoted scalars are text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tag {
    Null,
    Bool,
    Int,
    Float,
    Str,
    Merge,
    Timestamp,
    Value,
    Map,
    Seq,
    Other(String),
}

const CORE_PREFIX: &str = "tag:yaml.org,2002:";

impl Tag {
    fn named(name: &str) -> Tag {
        match name.strip_prefix(CORE_PREFIX) {
            Some("null") => Tag::Null,
            Some("bool") => Tag::Bool,
            Some("int") => Tag::Int,
            Some("float") => Tag::Float,
            Some("str") => Tag::Str,
            Some("merge") => Tag::Merge,
            Some("timestamp") => Tag::Timestamp,
            Some("value") => Tag::Value,
            Some("map") => Tag::Map,
            Some("seq") => Tag::Seq,
            _ => Tag::Other(name.to_owned()),
        }
    }
}

impl Node {
    pub fn scalar(text: impl Into<String>, style: ScalarStyle) -> Node {
        Node {
            kind: NodeKind::Scalar {
                text: text.into(),
                style,
            },
            mark: None,
            tag: None,
        }
    }

    #[must_use]
    pub fn tagged(mut self, tag: &str) -> Node {
        self.tag = Some(format!("{CORE_PREFIX}{tag}"));
        self
    }

    pub fn sequence(items: Vec<Node>) -> Node {
        Node {
            kind: NodeKind::Sequence { items, flow: false },
            mark: None,
            tag: None,
        }
    }

    pub fn mapping(pairs: Vec<(Node, Node)>) -> Node {
        Node {
            kind: NodeKind::Mapping { pairs, flow: false },
            mark: None,
            tag: None,
        }
    }

    pub fn tag(&self) -> Tag {
        if let Some(tag) = &self.tag {
            return Tag::named(tag);
        }
        match &self.kind {
            NodeKind::Scalar {
                text,
                style: ScalarStyle::Any | ScalarStyle::Plain,
            } => scalar::resolve(text),
            NodeKind::Scalar { .. } => Tag::Str,
            NodeKind::Sequence { .. } => Tag::Seq,
            NodeKind::Mapping { .. } => Tag::Map,
        }
    }

    /// A scalar's text; `None` for a collection (Yams' `Node.string`).
    pub fn string(&self) -> Option<&str> {
        match &self.kind {
            NodeKind::Scalar { text, .. } => Some(text),
            _ => None,
        }
    }

    /// Whether it's a plain `~`, `null`, `Null`, `NULL` or nothing: quoted `'null'` is text.
    pub fn is_null(&self) -> bool {
        matches!(&self.kind, NodeKind::Scalar { text, style: ScalarStyle::Plain | ScalarStyle::Any }
            if matches!(text.as_str(), "" | "~" | "null" | "Null" | "NULL"))
    }

    pub(crate) fn plain_text(&self) -> Option<&str> {
        match &self.kind {
            NodeKind::Scalar {
                text,
                style: ScalarStyle::Plain | ScalarStyle::Any,
            } => Some(text),
            _ => None,
        }
    }

    /// As a whole number, the way Yams reads one: plain only, `_` ignored, `0x`, `0b`, `0o` and a
    /// leading `0` (octal) prefixes, and `1:30` sexagesimal.
    pub fn int(&self) -> Option<i64> {
        self.plain_text().and_then(scalar::int)
    }

    /// As a number, the way Yams reads one: plain only, `.inf`, `.nan`, `_` ignored.
    pub fn double(&self) -> Option<f64> {
        self.plain_text().and_then(scalar::double)
    }

    /// As a bool, the way Yams reads one: not a `!!str`, and `true`, `yes`, `on` (any case) or
    /// their opposites.
    pub fn bool(&self) -> Option<bool> {
        if self.tag() == Tag::Str {
            return None;
        }
        match self.string()?.to_lowercase().as_str() {
            "true" | "yes" | "on" => Some(true),
            "false" | "no" | "off" => Some(false),
            _ => None,
        }
    }

    /// How an error names what it found: ``text `soon` ``, `a mapping`.
    pub(crate) fn kind_description(&self) -> String {
        match &self.kind {
            NodeKind::Scalar { .. } if self.is_null() => "nothing".to_owned(),
            NodeKind::Scalar { text, .. } => format!("text `{text}`"),
            NodeKind::Mapping { .. } => "a mapping".to_owned(),
            NodeKind::Sequence { .. } => "a list".to_owned(),
        }
    }

    /// Whether `self`, a mapping's key, is the key `name` as code looks it up: the same text
    /// and the tag `name` would resolve to as a plain scalar (Yams' `Mapping[string]`).
    pub(crate) fn is_key(&self, name: &str) -> bool {
        self.string() == Some(name) && self.tag() == scalar::resolve(name)
    }
}
