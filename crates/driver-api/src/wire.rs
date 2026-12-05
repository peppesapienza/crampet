//! The bytes on the wire: `JSONEncoder.driver` (sorted keys) and `JSONDecoder.driver`, both sides
//! (docs/08-interfaces.md §1). `serde_json` alone differs from Foundation in four ways, measured
//! against `contracts/driver/` and a Foundation probe (macOS 27):
//! - keys are sorted by their UTF-8 bytes (`"B" < "_x" < "a10" < "a9" < "aB"`);
//! - `/` is escaped as `\/`; of the control characters only `\b \t \n \f \r` have short escapes,
//!   the rest are `\u00xx` (lower-case hex); DEL, U+0080 and above, U+2028 are written as they are;
//! - a whole `Double` has no `.0` (`24`, not `24.0`);
//! - other doubles are the shortest round-trip digits, in exponent form (`1e-07`, `1e+16`) when the
//!   exponent is below -4 or from 16 up, like `%.17g`.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// `value` as `JSONEncoder.driver` encodes it.
pub fn encode(value: &impl Serialize) -> Result<Vec<u8>, serde_json::Error> {
    let value = serde_json::to_value(value)?;
    let mut out = Vec::new();
    write_value(&value, &mut out);
    Ok(out)
}

/// `T` as `JSONDecoder.driver` decodes it: unknown keys are ignored, as in Swift.
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    serde_json::from_slice(bytes)
}

fn write_value(value: &Value, out: &mut Vec<u8>) {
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
        Value::String(string) => write_string(string, out),
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_value(item, out);
            }
            out.push(b']');
        }
        Value::Object(map) => {
            // Sorted here, whatever order serde_json's map keeps (`preserve_order` may be on).
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
            out.push(b'{');
            for (i, (key, item)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_string(key, out);
                out.push(b':');
                write_value(item, out);
            }
            out.push(b'}');
        }
    }
}

fn write_string(string: &str, out: &mut Vec<u8>) {
    out.push(b'"');
    for character in string.chars() {
        match character {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            '/' => out.extend_from_slice(b"\\/"),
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

/// A `Double` as Foundation writes it (see the module's notes).
fn double(value: f64) -> String {
    // Rust's `{:e}` is the shortest round-trip form: `1.2345e3`, `5e-324`, `0e0`.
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

    /// Foundation's output for each, from a `JSONEncoder` probe on macOS 27.
    #[test]
    fn doubles_are_written_as_foundation_writes_them() {
        let cases = [
            (0.1, "0.1"),
            (1e-7, "1e-07"),
            (1e20, "1e+20"),
            (1e16, "1e+16"),
            (9_007_199_254_740_993.0, "9007199254740992"),
            (-0.0, "-0"),
            (5e-324, "5e-324"),
            (123_456_789.123, "123456789.123"),
            (1e15, "1000000000000000"),
            (0.000_001, "1e-06"),
            (24.0, "24"),
            (244.333_333_333_333_34, "244.33333333333334"),
            (-0.5, "-0.5"),
            (0.0001, "0.0001"),
        ];
        for (value, expected) in cases {
            assert_eq!(double(value), expected, "{value:e}");
        }
    }

    #[test]
    fn strings_are_escaped_as_foundation_escapes_them() {
        let all: String = (0u8..32).map(char::from).collect::<String>() + "\u{7f}\u{80}\u{2028}é/";
        let mut out = Vec::new();
        write_string(&all, &mut out);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "\"\\u0000\\u0001\\u0002\\u0003\\u0004\\u0005\\u0006\\u0007\\b\\t\\n\\u000b\\f\\r\
             \\u000e\\u000f\\u0010\\u0011\\u0012\\u0013\\u0014\\u0015\\u0016\\u0017\\u0018\\u0019\
             \\u001a\\u001b\\u001c\\u001d\\u001e\\u001f\u{7f}\u{80}\u{2028}é\\/\""
        );
    }

    #[test]
    fn keys_are_sorted_by_their_bytes() {
        let value =
            serde_json::json!({"b": 1, "B": 2, "a10": 3, "a9": 4, "_x": 5, "aB": 6, "ab": 7});
        assert_eq!(
            String::from_utf8(encode(&value).unwrap()).unwrap(),
            r#"{"B":2,"_x":5,"a10":3,"a9":4,"aB":6,"ab":7,"b":1}"#
        );
    }
}
