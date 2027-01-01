//! Compact JSON with the bytes Crampet's files, index and driver API have: Foundation's, which wrote
//! them first. `serde_json` alone differs in four ways, measured against `contracts/driver/` and a
//! Foundation probe (macOS 27):
//! - keys are sorted by their UTF-8 bytes (`"B" < "_x" < "a10" < "a9" < "aB"`);
//! - `/` is escaped as `\/`, unless the encoder was told not to ([`Slashes`]);
//! - a whole double has no `.0` (`24`, not `24.0`);
//! - other doubles are the shortest round-trip digits, in exponent form (`1e-07`, `1e+16`) when the
//!   exponent is below -4 or from 16 up, like `%.17g`.

use std::io;

use serde::Serialize;
use serde_json::ser::{Formatter, Serializer};

/// How `/` is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slashes {
    /// `\/`, Foundation's default: the driver API and the index.
    Escaped,
    /// `/`: the session's files and what `claude` is given.
    Plain,
}

/// `value` as compact JSON with sorted keys.
pub fn to_string(value: &impl Serialize, slashes: Slashes) -> Result<String, serde_json::Error> {
    // Through a `Value`, as only its maps can be sorted.
    let mut value = serde_json::to_value(value)?;
    value.sort_all_objects();
    let mut out = Vec::new();
    value.serialize(&mut Serializer::with_formatter(
        &mut out,
        Foundation { slashes },
    ))?;
    String::from_utf8(out).map_err(serde::ser::Error::custom)
}

struct Foundation {
    slashes: Slashes,
}

impl Formatter for Foundation {
    fn write_f64<W: ?Sized + io::Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(number(value).as_bytes())
    }

    fn write_string_fragment<W: ?Sized + io::Write>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        match self.slashes {
            Slashes::Escaped => writer.write_all(fragment.replace('/', "\\/").as_bytes()),
            Slashes::Plain => writer.write_all(fragment.as_bytes()),
        }
    }
}

fn number(value: f64) -> String {
    let magnitude = value.abs();
    if magnitude == 0.0 || (1e-4..1e16).contains(&magnitude) {
        // `Display` is decimal, with the shortest round-trip digits and no `.0`.
        value.to_string()
    } else {
        crate::text::exponent_form(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_is_written_as_foundation_writes_it() {
        // Given Foundation's output for each value, from a JSONEncoder probe on macOS 27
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

        // When / Then each double is written as Foundation writes it
        for (value, expected) in cases {
            assert_eq!(
                to_string(&value, Slashes::Escaped).unwrap(),
                expected,
                "{value:e}"
            );
        }
    }

    #[test]
    fn a_string_is_escaped_as_foundation_escapes_it() {
        // Given every control character, DEL, a C1 control, U+2028 and a slash
        let all: String = (0u8..32).map(char::from).collect::<String>() + "\u{7f}\u{80}\u{2028}é/";

        // When / Then each is escaped as Foundation escapes it
        assert_eq!(
            to_string(&all, Slashes::Escaped).unwrap(),
            "\"\\u0000\\u0001\\u0002\\u0003\\u0004\\u0005\\u0006\\u0007\\b\\t\\n\\u000b\\f\\r\
             \\u000e\\u000f\\u0010\\u0011\\u0012\\u0013\\u0014\\u0015\\u0016\\u0017\\u0018\\u0019\
             \\u001a\\u001b\\u001c\\u001d\\u001e\\u001f\u{7f}\u{80}\u{2028}é\\/\""
        );
    }

    #[test]
    fn slashes_are_escaped_unless_asked_to_stay_plain() {
        // Given a slash in a key and in a value
        let value = serde_json::json!({"a/b": "c/d"});

        // When / Then slashes are escaped unless asked to stay plain
        assert_eq!(
            to_string(&value, Slashes::Plain).unwrap(),
            r#"{"a/b":"c/d"}"#
        );
        assert_eq!(
            to_string(&value, Slashes::Escaped).unwrap(),
            r#"{"a\/b":"c\/d"}"#
        );
    }

    #[test]
    fn keys_are_sorted_by_their_bytes_at_every_depth() {
        // Given keys of mixed case, some with digits
        let value =
            serde_json::json!({"b": 1, "B": [{"z": 2, "a10": 3, "a9": 4}], "_x": 5, "aB": 6});

        // When / Then keys are sorted by their bytes at every depth
        assert_eq!(
            to_string(&value, Slashes::Escaped).unwrap(),
            r#"{"B":[{"a10":3,"a9":4,"z":2}],"_x":5,"aB":6,"b":1}"#
        );
    }
}
