//! A problem at a place in a YAML file, and how it becomes a located `CrampetError`.

use std::fmt::{self, Write as _};

use crampet_primitives::CrampetError;

use crate::format::{Format, NamedItems};
use crate::node::{Mark, Node, NodeKind};

/// A key of a mapping, or an index into a list: one step of a path into the file (Swift's
/// `CodingKey`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathComponent {
    pub key: String,
    pub index: Option<usize>,
}

impl PathComponent {
    pub fn key(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            index: None,
        }
    }

    pub fn index(index: usize) -> Self {
        Self {
            key: index.to_string(),
            index: Some(index),
        }
    }
}

/// A problem at a place in a YAML file, named by its path until the file's node tree turns that
/// into a line, a column and, for a named item, its name (`Format::decode`).
#[derive(Debug, Clone, PartialEq)]
pub struct ReadError(Box<Inner>);

#[derive(Debug, Clone, PartialEq)]
struct Inner {
    path: Vec<PathComponent>,
    /// Whether it's about the last key of `path` (an unknown key), not its value.
    is_about_key: bool,
    message: String,
    hint: Option<String>,
    /// What the value should have been: the message then says what it is.
    expected: Option<String>,
    /// Where a YAML syntax error is, which has no path.
    mark: Option<Mark>,
}

impl ReadError {
    pub fn new(path: &[PathComponent], message: impl Into<String>) -> Self {
        Self(Box::new(Inner {
            path: path.to_vec(),
            is_about_key: false,
            message: message.into(),
            hint: None,
            expected: None,
            mark: None,
        }))
    }

    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.0.hint = Some(hint.into());
        self
    }

    /// About the last key of the path (an unknown key), so it's located at the key, not its value.
    #[must_use]
    pub fn about_key(mut self) -> Self {
        self.0.is_about_key = true;
        self
    }

    /// The value at `path` isn't `expected` ("a mapping", "a whole number").
    pub fn expected(path: &[PathComponent], expected: impl Into<String>) -> Self {
        let mut error = Self::new(path, "");
        error.0.expected = Some(expected.into());
        error
    }

    pub(crate) fn syntax(message: impl Into<String>, mark: Option<Mark>) -> Self {
        let mut error = Self::new(&[], message);
        error.0.mark = mark;
        error
    }

    /// `error`, a broken invariant, at `path`.
    pub fn locating(error: CrampetError, path: &[PathComponent]) -> Self {
        let mut located = Self::new(path, error.message);
        located.0.hint = error.hint;
        located
    }

    /// Located in the file `root` was composed from, or by JSON Pointer (`by_pointer`) for one
    /// built from a `Value`, which has no lines.
    #[track_caller]
    pub(crate) fn located(
        &self,
        root: Option<&Node>,
        format: &Format,
        source: Option<&str>,
        by_pointer: bool,
    ) -> CrampetError {
        let (key, value) = root.map_or((None, None), |root| {
            let (key, value) = root.descendant(&self.0.path);
            (key, Some(value))
        });
        let items = format.named_items.as_ref();
        let item = root
            .zip(items)
            .and_then(|(root, items)| self.item_name(root, items));
        let mut location = source.unwrap_or(format.name).to_owned();
        if by_pointer {
            if !self.0.path.is_empty() {
                location += " at ";
                location += &self.pointer(item, items);
            }
        } else if let Some(mark) = self
            .0
            .mark
            .or_else(|| if self.0.is_about_key { key } else { value }.and_then(|n| n.mark))
        {
            let _ = write!(location, ":{}:{}", mark.line, mark.column);
        }
        // A pointer already names the item.
        let prefix = match (item, items) {
            (Some(item), Some(items)) if !by_pointer => format!("{} {item}: ", items.noun),
            _ => String::new(),
        };
        let message = match &self.0.expected {
            Some(expected) => format!(
                "Expected {expected}, found {}",
                value.map_or_else(|| "nothing".to_owned(), Node::kind_description)
            ),
            None => self.0.message.clone(),
        };
        CrampetError::with_optional_hint(
            format.error_code,
            format!("{location}: {prefix}{message}"),
            self.0.hint.clone(),
        )
    }

    /// The name of the item the error is in (`s3` for `step s3`), if any.
    fn item_name<'a>(&self, root: &'a Node, items: &NamedItems) -> Option<&'a str> {
        if self.0.path.len() < 2 || self.0.path[0].key != items.list {
            return None;
        }
        let item = root.descendant(&self.0.path[..2]).1;
        item.descendant(&[PathComponent::key(items.key)]).1.string()
    }

    /// The path as a JSON Pointer (RFC 6901), with a named item's index replaced by its key, as a
    /// flow patch addresses it: `/steps/{id=s4}/tapOn`.
    fn pointer(&self, item: Option<&str>, items: Option<&NamedItems>) -> String {
        let mut pointer = String::new();
        for (offset, component) in self.0.path.iter().enumerate() {
            if let (1, Some(item), Some(items)) = (offset, item, items) {
                let _ = write!(pointer, "/{{{}={item}}}", items.key);
                continue;
            }
            let token = component
                .index
                .map_or(component.key.clone(), |i| i.to_string());
            let _ = write!(pointer, "/{}", token.replace('~', "~0").replace('/', "~1"));
        }
        pointer
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path: Vec<&str> = self.0.path.iter().map(|c| c.key.as_str()).collect();
        match &self.0.expected {
            Some(expected) => write!(f, "{}: Expected {expected}", path.join(".")),
            None => write!(f, "{}: {}", path.join("."), self.0.message),
        }
    }
}

impl std::error::Error for ReadError {}

impl Node {
    /// The node at `path`, or the deepest one on it that exists, and the key it's under.
    pub(crate) fn descendant(&self, path: &[PathComponent]) -> (Option<&Node>, &Node) {
        let (mut key, mut value) = (None, self);
        for component in path {
            match &value.kind {
                NodeKind::Sequence { items, .. } => {
                    let Some(item) = component.index.and_then(|index| items.get(index)) else {
                        return (key, value);
                    };
                    (key, value) = (None, item);
                }
                NodeKind::Mapping { pairs, .. } => {
                    let Some((k, v)) = pairs
                        .iter()
                        .find(|(k, _)| k.string() == Some(component.key.as_str()))
                    else {
                        return (key, value);
                    };
                    (key, value) = (Some(k), v);
                }
                NodeKind::Scalar { .. } => return (key, value),
            }
        }
        (key, value)
    }
}
