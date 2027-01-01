//! Numbers and strings as Crampet's text formats spell them: the flow file, `claude`'s arguments and
//! what's quoted to an agent. They're contracts, so they don't follow Rust's `Display` or `Debug`.

use std::fmt::Write as _;

/// The shortest digits that read back as `value`, always with a fraction or an exponent: decimal
/// from 1e-4 up to 2^53 (`0.5`, `1.0`), else in exponent form (`1e-05`, `1e+16`).
pub fn double(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_owned();
    }
    if value.is_infinite() {
        return if value < 0.0 { "-inf" } else { "inf" }.to_owned();
    }
    let magnitude = value.abs();
    // 2^53, the largest integer every smaller one is exact below.
    if magnitude == 0.0 || (1e-4..=9_007_199_254_740_992.0).contains(&magnitude) {
        // `{:?}` is decimal in this range, with `.0` on whole numbers.
        format!("{value:?}")
    } else {
        exponent_form(value)
    }
}

/// `1.5e-05`: the shortest digits, and an exponent with its sign and at least two digits.
pub(crate) fn exponent_form(value: f64) -> String {
    let scientific = format!("{value:e}");
    match scientific.split_once("e-") {
        Some((mantissa, exponent)) => format!("{mantissa}e-{exponent:0>2}"),
        None => match scientific.split_once('e') {
            Some((mantissa, exponent)) => format!("{mantissa}e+{exponent:0>2}"),
            None => scientific,
        },
    }
}

/// `text` in double quotes on one line: `\\ \" \n \r \t \0`, and other control characters as
/// `\u{…}`, so an app's text can't break the line it's quoted in.
pub fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_is_spelled_as_the_flow_file_has_it() {
        // Given the doubles, with Swift 6.4's spelling of each (printed once by a throwaway script)
        let cases: [(f64, &str); 29] = [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (0.5, "0.5"),
            (0.82, "0.82"),
            (0.1, "0.1"),
            (0.0001, "0.0001"),
            (0.00012, "0.00012"),
            (0.00001, "1e-05"),
            (0.000_015, "1.5e-05"),
            (1e-10, "1e-10"),
            (123_456.789, "123456.789"),
            (9_007_199_254_740_992.0, "9007199254740992.0"),
            (9_007_199_254_740_994.0, "9.007199254740994e+15"),
            (1e16, "1e+16"),
            (1.5e16, "1.5e+16"),
            (1e17, "1e+17"),
            (1e300, "1e+300"),
            (5e-324, "5e-324"),
            (0.333_333_333_333_333_3, "0.3333333333333333"),
            (2.0 / 3.0, "0.6666666666666666"),
            (1e15, "1000000000000000.0"),
            (123.0, "123.0"),
            (1e-4, "0.0001"),
            (9.999e-5, "9.999e-05"),
            (1_234_567_890_123_456.7, "1234567890123456.8"),
            (4_503_599_627_370_496.5, "4503599627370496.0"),
            (9_007_199_254_740_991.0, "9007199254740991.0"),
            (18_014_398_509_481_984.0, "1.8014398509481984e+16"),
        ];
        // When / Then each double is spelled as Swift spells it
        for (value, expected) in cases {
            assert_eq!(double(value), expected, "{value:e}");
        }
    }

    #[test]
    fn a_quoted_text_is_escaped_and_stays_on_its_line() {
        // Given a text with quotes, a backslash and control characters
        let text = "a \"b\"\n\\\u{1b}";

        // When / Then it is quoted and escaped on one line
        assert_eq!(quoted(text), r#""a \"b\"\n\\\u{1b}""#);
    }
}
