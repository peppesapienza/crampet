//! A YAML file's data as plain values, for patches.

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::node::{Node, NodeKind, ScalarStyle, Tag};
use crate::read_error::{PathComponent, ReadError};

/// A YAML file's data as plain values: what a JSON Patch edits (a flow patch,
/// docs/04-flow-format.md "Versioning & patches") between `Format::value` and reading it
/// strictly with `Format::decode_value`. Serialises as the JSON value it maps to, so patches
/// carry it.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Double(f64),
    String(String),
    List(Vec<Value>),
    Mapping(BTreeMap<String, Value>),
}

impl Value {
    /// A scalar's kind is its resolved tag, so a quoted `"500"` stays text, as the strict reader
    /// sees it.
    pub(crate) fn from_node(node: &Node, path: &[PathComponent]) -> Result<Value, ReadError> {
        match &node.kind {
            NodeKind::Scalar { text, .. } => Ok(match node.tag() {
                Tag::Null => Value::Null,
                Tag::Bool if node.bool().is_some() => Value::Bool(node.bool().unwrap_or_default()),
                Tag::Int if node.int().is_some() => Value::Int(node.int().unwrap_or_default()),
                Tag::Float if node.double().is_some() => {
                    Value::Double(node.double().unwrap_or_default())
                }
                _ => Value::String(text.clone()),
            }),
            NodeKind::Sequence { items, .. } => items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let mut path = path.to_vec();
                    path.push(PathComponent::index(index));
                    Value::from_node(item, &path)
                })
                .collect::<Result<_, _>>()
                .map(Value::List),
            NodeKind::Mapping { pairs, .. } => {
                let mut mapping = BTreeMap::new();
                for (key, value) in pairs {
                    let Some(name) = key.string() else {
                        return Err(ReadError::new(path, "Only text keys are supported"));
                    };
                    let mut path = path.to_vec();
                    path.push(PathComponent::key(name));
                    mapping.insert(name.to_owned(), Value::from_node(value, &path)?);
                }
                Ok(Value::Mapping(mapping))
            }
        }
    }

    /// A node the strict reader reads as this value: text double-quoted, everything else plain.
    pub(crate) fn to_node(&self) -> Node {
        let plain = |text: String, tag: &str| Node::scalar(text, ScalarStyle::Plain).tagged(tag);
        match self {
            Value::Null => plain("null".to_owned(), "null"),
            Value::Bool(bool) => plain(bool.to_string(), "bool"),
            Value::Int(int) => plain(int.to_string(), "int"),
            Value::Double(double) => plain(format!("{double:?}"), "float"),
            Value::String(string) => {
                Node::scalar(string.clone(), ScalarStyle::DoubleQuoted).tagged("str")
            }
            Value::List(items) => Node::sequence(items.iter().map(Value::to_node).collect()),
            Value::Mapping(mapping) => Node::mapping(
                mapping
                    .iter()
                    .map(|(key, value)| {
                        (
                            Node::scalar(key.clone(), ScalarStyle::Any).tagged("str"),
                            value.to_node(),
                        )
                    })
                    .collect(),
            ),
        }
    }
}

/// As JSON, for messages: `{"label": "Continue"}`.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn quoted(text: &str) -> String {
            format!(
                "\"{}\"",
                text.replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('\n', "\\n")
            )
        }
        match self {
            Value::Null => f.write_str("null"),
            Value::Bool(bool) => write!(f, "{bool}"),
            Value::Int(int) => write!(f, "{int}"),
            Value::Double(double) => write!(f, "{double:?}"),
            Value::String(string) => f.write_str(&quoted(string)),
            Value::List(items) => {
                let items: Vec<String> = items.iter().map(ToString::to_string).collect();
                write!(f, "[{}]", items.join(", "))
            }
            Value::Mapping(mapping) => {
                let pairs: Vec<String> = mapping
                    .iter()
                    .map(|(key, value)| format!("{}: {value}", quoted(key)))
                    .collect();
                write!(f, "{{{}}}", pairs.join(", "))
            }
        }
    }
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Value::Null => serializer.serialize_unit(),
            Value::Bool(bool) => serializer.serialize_bool(*bool),
            Value::Int(int) => serializer.serialize_i64(*int),
            Value::Double(double) => serializer.serialize_f64(*double),
            Value::String(string) => serializer.serialize_str(string),
            Value::List(items) => items.serialize(serializer),
            Value::Mapping(mapping) => mapping.serialize(serializer),
        }
    }
}

/// Like Swift's: a whole number reads as `Int` even when written `2.0`, as `Int` is tried before
/// `Double`.
impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ValueVisitor;

        impl<'de> Visitor<'de> for ValueVisitor {
            type Value = Value;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON value")
            }

            fn visit_unit<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }

            fn visit_none<E>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }

            fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
                Ok(Value::Bool(value))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
                Ok(Value::Int(value))
            }

            #[expect(
                clippy::cast_precision_loss,
                reason = "an integer past i64 is read as a double"
            )]
            fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
                Ok(i64::try_from(value).map_or(Value::Double(value as f64), Value::Int))
            }

            #[expect(
                clippy::cast_possible_truncation,
                reason = "the guard keeps it inside i64"
            )]
            fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
                let whole = value.fract() == 0.0 && value.abs() < 9.2e18;
                Ok(if whole {
                    Value::Int(value as i64)
                } else {
                    Value::Double(value)
                })
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> {
                Ok(Value::String(value.to_owned()))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Value::List(items))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
                let mut mapping = BTreeMap::new();
                while let Some((key, value)) = map.next_entry::<String, Value>()? {
                    mapping.insert(key, value);
                }
                Ok(Value::Mapping(mapping))
            }
        }

        deserializer.deserialize_any(ValueVisitor)
    }
}
