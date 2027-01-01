//! An edit to a flow: an RFC 6902 JSON Patch over the flow file's data.

mod applying;
mod pointer;
mod promoting;

use std::fmt;

use crampet_yaml::Value;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub use pointer::Pointer;

/// An edit to a flow, as authoring reviews and heal proposals express one: an RFC 6902 JSON Patch
/// over the flow file's data, with steps addressed by id (docs/04-flow-format.md, Versioning &
/// patches). It carries no version: whoever keeps one keeps its base flow's canonical text, and
/// it's stale once the flow's `yaml` differs (D23). A JSON Patch document is a list of operations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FlowPatch {
    pub operations: Vec<Operation>,
}

impl FlowPatch {
    pub fn new(operations: Vec<Operation>) -> Self {
        Self { operations }
    }
}

/// One RFC 6902 operation; its values are the flow file's data, as JSON.
#[derive(Debug, Clone, PartialEq)]
pub enum Operation {
    /// Sets a key, or inserts into a list before the item `path` names (`-`: at the end).
    Add(Pointer, Value),
    Remove(Pointer),
    Replace(Pointer, Value),
    Move {
        from: Pointer,
        to: Pointer,
    },
    Copy {
        from: Pointer,
        to: Pointer,
    },
    /// Applies only if `path` holds the value (numbers compare by value).
    Test(Pointer, Value),
}

impl Operation {
    /// What it changes or tests.
    pub fn path(&self) -> &Pointer {
        match self {
            Self::Add(path, _)
            | Self::Remove(path)
            | Self::Replace(path, _)
            | Self::Test(path, _) => path,
            Self::Move { to, .. } | Self::Copy { to, .. } => to,
        }
    }

    /// Where `move` and `copy` take their value from.
    pub fn from(&self) -> Option<&Pointer> {
        match self {
            Self::Move { from, .. } | Self::Copy { from, .. } => Some(from),
            Self::Add(..) | Self::Remove(_) | Self::Replace(..) | Self::Test(..) => None,
        }
    }

    /// Its `op` in JSON.
    fn name(&self) -> &'static str {
        match self {
            Self::Add(..) => "add",
            Self::Remove(_) => "remove",
            Self::Replace(..) => "replace",
            Self::Move { .. } => "move",
            Self::Copy { .. } => "copy",
            Self::Test(..) => "test",
        }
    }

    fn value(&self) -> Option<&Value> {
        match self {
            Self::Add(_, value) | Self::Replace(_, value) | Self::Test(_, value) => Some(value),
            Self::Remove(_) | Self::Move { .. } | Self::Copy { .. } => None,
        }
    }
}

/// `replace /steps/{id=s4}/tapOn/selector`, `move /steps/{id=s5} to /steps/{id=s2}`.
impl fmt::Display for Operation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.from() {
            Some(from) => write!(f, "{} {from} to {}", self.name(), self.path()),
            None => write!(f, "{} {}", self.name(), self.path()),
        }
    }
}

/// The JSON shape: `op`, `from` when it has one, `path`, and `value` when it has one.
#[derive(Serialize, Deserialize)]
struct Wire {
    op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<Pointer>,
    path: Pointer,
    // `"value": null` is a value: only a missing member is `None`.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    value: Option<Value>,
}

fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

impl Serialize for Operation {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Wire {
            op: self.name().to_owned(),
            from: self.from().cloned(),
            path: self.path().clone(),
            value: self.value().cloned(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Operation {
    /// RFC 6902 ignores members an operation doesn't use; a missing one it needs is an error.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = Wire::deserialize(deserializer)?;
        let op = wire.op;
        let value = || {
            wire.value
                .clone()
                .ok_or_else(|| D::Error::custom(format!("`{op}` needs a `value`")))
        };
        let from = || {
            wire.from
                .clone()
                .ok_or_else(|| D::Error::custom(format!("`{op}` needs a `from`")))
        };
        let path = wire.path.clone();
        Ok(match op.as_str() {
            "add" => Self::Add(path, value()?),
            "remove" => Self::Remove(path),
            "replace" => Self::Replace(path, value()?),
            "move" => Self::Move {
                from: from()?,
                to: path,
            },
            "copy" => Self::Copy {
                from: from()?,
                to: path,
            },
            "test" => Self::Test(path, value()?),
            _ => {
                return Err(D::Error::custom(format!(
                    "`{op}` isn't a JSON Patch operation: use add, remove, replace, move, copy or test"
                )));
            }
        })
    }
}
