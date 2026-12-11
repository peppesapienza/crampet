//! Any JSON value as `claude` sends it, and the bytes it re-encodes to for the MCP config file and a
//! structured answer (`crampet_primitives::json`, slashes plain).

use std::collections::BTreeMap;
use std::fmt;

use crampet_primitives::json::{self, Slashes};
use serde::{Serialize, Serializer};
use serde_json::Value;

/// Any JSON value, e.g. a tool call's arguments as the model sent them.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    /// A number without a fraction that fits an `Int` (64 bits), kept exact.
    Integer(i64),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    /// Compact JSON with sorted keys, slashes unescaped.
    pub fn json_data(&self) -> Vec<u8> {
        self.to_string().into_bytes()
    }

    /// `value` as `JSONValue`'s decoder reads it: a whole number that fits 64 bits is an
    /// `Integer`, any other number a `Number`.
    pub(crate) fn from_value(value: &Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Bool(flag) => Self::Bool(*flag),
            Value::Number(number) => integer(number).map_or_else(
                || Self::Number(number.as_f64().unwrap_or(f64::NAN)),
                Self::Integer,
            ),
            Value::String(string) => Self::String(string.clone()),
            Value::Array(items) => Self::Array(items.iter().map(Self::from_value).collect()),
            Value::Object(map) => Self::Object(
                map.iter()
                    .map(|(key, item)| (key.clone(), Self::from_value(item)))
                    .collect(),
            ),
        }
    }
}

impl Serialize for JsonValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Null => serializer.serialize_unit(),
            Self::Bool(flag) => serializer.serialize_bool(*flag),
            Self::Integer(integer) => serializer.serialize_i64(*integer),
            Self::Number(number) => serializer.serialize_f64(*number),
            Self::String(string) => serializer.serialize_str(string),
            Self::Array(items) => serializer.collect_seq(items),
            Self::Object(map) => serializer.collect_map(map),
        }
    }
}

impl fmt::Display for JsonValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&json::to_string(self, Slashes::Plain).map_err(|_| fmt::Error)?)
    }
}

/// The number as an exact 64-bit integer, as Swift's `JSONDecoder` decodes `Int`: an integer in
/// range, or a float that is a whole number in range (`1.0`, `1e2`; not `12.5`), as measured in
/// tests/golden/transcripts/edge-cases.
pub(crate) fn integer(number: &serde_json::Number) -> Option<i64> {
    if let Some(integer) = number.as_i64() {
        return Some(integer);
    }
    if !number.is_f64() {
        return None; // An integer past `i64::MAX`.
    }
    let float = number.as_f64()?;
    // -2^63 is exact as an f64; 2^63 is past the range.
    #[expect(clippy::cast_precision_loss, reason = "-2^63 is exact as an f64")]
    let in_range = float.fract() == 0.0 && float >= i64::MIN as f64 && float < -(i64::MIN as f64);
    #[expect(clippy::cast_possible_truncation, reason = "`in_range` checked it")]
    in_range.then_some(float as i64)
}

/// `text` as JSON, keeping the first of a key that appears twice in an object, as Swift's
/// `JSONDecoder` does (`serde_json` keeps the last).
pub(crate) fn parse(text: &str) -> serde_json::Result<Value> {
    use serde::de::DeserializeSeed;
    let mut deserializer = serde_json::Deserializer::from_str(text);
    let value = FirstKeyWins.deserialize(&mut deserializer)?;
    deserializer.end()?;
    Ok(value)
}

struct FirstKeyWins;

impl<'de> serde::de::DeserializeSeed<'de> for FirstKeyWins {
    type Value = Value;

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> serde::de::Visitor<'de> for FirstKeyWins {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any JSON value")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(Value::String(value.to_owned()))
    }

    fn visit_string<E>(self, value: String) -> Result<Value, E> {
        Ok(Value::String(value))
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(FirstKeyWins)? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut object = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            let value = map.next_value_seed(FirstKeyWins)?;
            object.entry(key).or_insert(value);
        }
        Ok(Value::Object(object))
    }
}
