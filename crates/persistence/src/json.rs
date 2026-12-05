//! The bytes of a session's files, as Swift's `JSONEncoder.sessionFiles` writes them (sorted keys,
//! slashes unescaped, ISO 8601 dates) and of the index's JSON columns, as GRDB's encoder writes
//! them (sorted keys, slashes escaped). `serde_json` alone differs from Foundation in how it
//! sorts keys, escapes control characters and writes doubles; these are `crampet-driver-api`'s
//! rules (its `wire` module), measured against Foundation, which Persistence may not depend on.

use serde::Serialize;
use serde_json::Value;

/// `value` as `JSONEncoder.sessionFiles` encodes it.
pub(crate) fn session_files(value: &impl Serialize) -> Result<Vec<u8>, serde_json::Error> {
    encode(value, false)
}

/// `value` as GRDB encodes a JSON column: `JSONEncoder` with sorted keys, `/` escaped.
pub(crate) fn database(value: &impl Serialize) -> Result<String, serde_json::Error> {
    let bytes = encode(value, true)?;
    Ok(String::from_utf8(bytes).expect("JSON is UTF-8"))
}

fn encode(value: &impl Serialize, escape_slashes: bool) -> Result<Vec<u8>, serde_json::Error> {
    let value = serde_json::to_value(value)?;
    let mut out = Vec::new();
    write_value(&value, escape_slashes, &mut out);
    Ok(out)
}

fn write_value(value: &Value, escape_slashes: bool, out: &mut Vec<u8>) {
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(flag) => out.extend_from_slice(if *flag { b"true" } else { b"false" }),
        Value::Number(number) => {
            if let Some(float) = number.as_f64().filter(|_| number.is_f64()) {
                out.extend_from_slice(double(float).as_bytes());
            } else {
                out.extend_from_slice(number.to_string().as_bytes());
            }
        }
        Value::String(string) => write_string(string, escape_slashes, out),
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_value(item, escape_slashes, out);
            }
            out.push(b']');
        }
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
            out.push(b'{');
            for (i, (key, item)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_string(key, escape_slashes, out);
                out.push(b':');
                write_value(item, escape_slashes, out);
            }
            out.push(b'}');
        }
    }
}

fn write_string(string: &str, escape_slashes: bool, out: &mut Vec<u8>) {
    out.push(b'"');
    for character in string.chars() {
        match character {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            '/' if escape_slashes => out.extend_from_slice(b"\\/"),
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

/// A `Double` as Foundation writes it: no `.0` when whole, the shortest round-trip digits, in
/// exponent form below 1e-4 and from 1e16.
fn double(value: f64) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slashes_are_escaped_only_in_the_index() {
        let value = serde_json::json!({"b": "a/b", "a": 402.0, "c": 0.5});
        assert_eq!(
            String::from_utf8(session_files(&value).unwrap()).unwrap(),
            r#"{"a":402,"b":"a/b","c":0.5}"#
        );
        assert_eq!(database(&value).unwrap(), r#"{"a":402,"b":"a\/b","c":0.5}"#);
    }
}
