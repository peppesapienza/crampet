//! `JSONValue.swift`, and the bytes Foundation's `JSONEncoder` writes with `.sortedKeys` and
//! `.withoutEscapingSlashes`: what the MCP config file and a decoded tool input or structured
//! answer re-encode to. `serde_json` alone sorts keys, escapes control characters and writes
//! doubles differently; these are crampet-driver-api's measured rules (its `wire` module), which
//! Agents may not depend on (crates/architecture).

use std::collections::BTreeMap;
use std::fmt;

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
        let mut out = Vec::new();
        self.write(&mut out);
        out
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

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Self::Null => out.extend_from_slice(b"null"),
            Self::Bool(flag) => out.extend_from_slice(if *flag { b"true" } else { b"false" }),
            Self::Integer(integer) => out.extend_from_slice(integer.to_string().as_bytes()),
            Self::Number(number) => out.extend_from_slice(double(*number).as_bytes()),
            Self::String(string) => write_string(string, out),
            Self::Array(items) => {
                out.push(b'[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(b',');
                    }
                    item.write(out);
                }
                out.push(b']');
            }
            Self::Object(map) => {
                // By UTF-8 bytes, as Foundation sorts them; `BTreeMap<String>` orders the same.
                out.push(b'{');
                for (index, (key, item)) in map.iter().enumerate() {
                    if index > 0 {
                        out.push(b',');
                    }
                    write_string(key, out);
                    out.push(b':');
                    item.write(out);
                }
                out.push(b'}');
            }
        }
    }
}

impl fmt::Display for JsonValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&String::from_utf8_lossy(&self.json_data()))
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
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let in_range = float.fract() == 0.0 && float >= i64::MIN as f64 && float < -(i64::MIN as f64);
    #[allow(clippy::cast_possible_truncation)]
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

/// A string in the bytes Foundation writes, slashes unescaped.
pub(crate) fn write_string(string: &str, out: &mut Vec<u8>) {
    out.push(b'"');
    for character in string.chars() {
        match character {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            '\u{8}' => out.extend_from_slice(b"\\b"),
            '\t' => out.extend_from_slice(b"\\t"),
            '\n' => out.extend_from_slice(b"\\n"),
            '\u{c}' => out.extend_from_slice(b"\\f"),
            '\r' => out.extend_from_slice(b"\\r"),
            control if u32::from(control) < 0x20 => {
                out.extend_from_slice(format!("\\u{:04x}", u32::from(control)).as_bytes());
            }
            other => {
                let mut buffer = [0; 4];
                out.extend_from_slice(other.encode_utf8(&mut buffer).as_bytes());
            }
        }
    }
    out.push(b'"');
}

/// A `Double` as Foundation's `JSONEncoder` writes it: no `.0` when whole, the shortest
/// round-trip digits, in exponent form below 1e-4 and from 1e16.
pub(crate) fn double(value: f64) -> String {
    let scientific = format!("{:e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e').expect("`{:e}` has an exponent");
    let exponent: i32 = exponent.parse().expect("an integer exponent");
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if !(-4..16).contains(&exponent) {
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        return format!("{sign}{mantissa}e{exponent_sign}{:02}", exponent.abs());
    }
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let point = usize::try_from(exponent + 1).unwrap_or(0);
    let fixed = if exponent < 0 {
        let zeros = "0".repeat(usize::try_from(-exponent - 1).unwrap_or(0));
        format!("0.{zeros}{digits}")
    } else if digits.len() <= point {
        format!("{digits}{}", "0".repeat(point - digits.len()))
    } else {
        format!("{}.{}", &digits[..point], &digits[point..])
    };
    format!("{sign}{fixed}")
}

/// A `Double` as Swift's `description` prints it (`String(5.0)` is `5.0`, `1e-05`, `1e+16`), for
/// `--max-budget-usd`.
pub(crate) fn swift_double(value: f64) -> String {
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.to_owned();
    }
    if value.is_nan() {
        return "nan".to_owned();
    }
    let magnitude = value.abs();
    if magnitude != 0.0 && !(1e-4..1e16).contains(&magnitude) {
        let scientific = format!("{value:e}");
        let (mantissa, exponent) = scientific.split_once('e').expect("`{:e}` has an exponent");
        let exponent: i32 = exponent.parse().expect("an integer exponent");
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        return format!("{mantissa}e{exponent_sign}{:02}", exponent.abs());
    }
    format!("{value:?}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swift_prints_doubles_as_it_does() {
        for (value, printed) in [
            (5.0, "5.0"),
            (0.5, "0.5"),
            (0.0421, "0.0421"),
            (1e-5, "1e-05"),
            (1e16, "1e+16"),
            (123_456.75, "123456.75"),
        ] {
            assert_eq!(swift_double(value), printed);
        }
    }
}
