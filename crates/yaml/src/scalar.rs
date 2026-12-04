//! Yams' default resolver and scalar constructors, which the Swift reader's behaviour rests on:
//! which plain scalars are null, bools, ints and floats, and how ints and floats are read.

use crate::node::Tag;

/// The tag Yams' default resolver gives a plain scalar: its rules in order, first match wins.
pub(crate) fn resolve(text: &str) -> Tag {
    if is_bool(text) {
        Tag::Bool
    } else if is_int(text) {
        Tag::Int
    } else if is_float(text) {
        Tag::Float
    } else if text == "<<" {
        Tag::Merge
    } else if matches!(text, "" | "~" | "null" | "Null" | "NULL") {
        Tag::Null
    } else if is_timestamp(text) {
        Tag::Timestamp
    } else if text == "=" {
        Tag::Value
    } else {
        Tag::Str
    }
}

fn is_bool(text: &str) -> bool {
    matches!(
        text,
        "yes"
            | "Yes"
            | "YES"
            | "no"
            | "No"
            | "NO"
            | "true"
            | "True"
            | "TRUE"
            | "false"
            | "False"
            | "FALSE"
            | "on"
            | "On"
            | "ON"
            | "off"
            | "Off"
            | "OFF"
    )
}

fn unsigned(text: &str) -> &str {
    text.strip_prefix(['-', '+']).unwrap_or(text)
}

fn all_of(text: &str, allowed: impl Fn(char) -> bool) -> bool {
    !text.is_empty() && text.chars().all(allowed)
}

/// `[0-9][0-9_]*` and the like: a first character, then any of `rest`.
fn starts_then(text: &str, first: impl Fn(char) -> bool, rest: impl Fn(char) -> bool) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(first) && chars.all(rest)
}

fn digit_or_underscore(c: char) -> bool {
    c.is_ascii_digit() || c == '_'
}

/// `(?::[0-5]?[0-9])+`
fn is_sexagesimal_tail(text: &str) -> bool {
    !text.is_empty()
        && text.strip_prefix(':').is_some_and(|tail| {
            tail.split(':').all(|part| match part.as_bytes() {
                [d] => d.is_ascii_digit(),
                [a, b] => (b'0'..=b'5').contains(a) && b.is_ascii_digit(),
                _ => false,
            })
        })
}

fn is_int(text: &str) -> bool {
    let body = unsigned(text);
    if let Some(binary) = body.strip_prefix("0b") {
        return all_of(binary, |c| matches!(c, '0' | '1' | '_'));
    }
    if let Some(hex) = body.strip_prefix("0x") {
        return all_of(hex, |c| c.is_ascii_hexdigit() || c == '_');
    }
    // `0o?[0-7_]+`
    if let Some(octal) = body.strip_prefix('0') {
        let octal = octal.strip_prefix('o').unwrap_or(octal);
        if all_of(octal, |c| matches!(c, '0'..='7' | '_')) {
            return true;
        }
    }
    if body == "0" || starts_then(body, |c| matches!(c, '1'..='9'), digit_or_underscore) {
        return true;
    }
    // `[1-9][0-9_]*(?::[0-5]?[0-9])+`
    body.find(':').is_some_and(|colon| {
        starts_then(
            &body[..colon],
            |c| matches!(c, '1'..='9'),
            digit_or_underscore,
        ) && is_sexagesimal_tail(&body[colon..])
    })
}

fn is_float(text: &str) -> bool {
    // `\.(?:nan|NaN|NAN)` and `[-+]?\.(?:inf|Inf|INF)`
    if matches!(text, ".nan" | ".NaN" | ".NAN")
        || matches!(unsigned(text), ".inf" | ".Inf" | ".INF")
    {
        return true;
    }
    // `\.[0-9_]+(?:[eE][-+][0-9]+)?`
    if let Some(fraction) = text.strip_prefix('.') {
        let (digits, exponent) = split_exponent(fraction);
        return all_of(digits, digit_or_underscore)
            && exponent.is_none_or(|e| {
                e.strip_prefix(['-', '+'])
                    .is_some_and(|e| all_of(e, |c| c.is_ascii_digit()))
            });
    }
    let body = unsigned(text);
    // `[0-9][0-9_]*(?::[0-5]?[0-9])+\.[0-9_]*`
    if let Some(colon) = body.find(':') {
        let Some(dot) = body.rfind('.') else {
            return false;
        };
        return dot > colon
            && starts_then(&body[..colon], |c| c.is_ascii_digit(), digit_or_underscore)
            && is_sexagesimal_tail(&body[colon..dot])
            && body[dot + 1..].chars().all(digit_or_underscore);
    }
    // `[0-9][0-9_]*(?:\.[0-9_]*)?(?:[eE][-+]?[0-9]+)?`
    let (mantissa, exponent) = split_exponent(body);
    let (whole, fraction) = mantissa
        .split_once('.')
        .map_or((mantissa, None), |(w, f)| (w, Some(f)));
    starts_then(whole, |c| c.is_ascii_digit(), digit_or_underscore)
        && fraction.is_none_or(|f| f.chars().all(digit_or_underscore))
        && exponent.is_none_or(|e| {
            all_of(e.strip_prefix(['-', '+']).unwrap_or(e), |c| {
                c.is_ascii_digit()
            })
        })
}

fn split_exponent(text: &str) -> (&str, Option<&str>) {
    match text.find(['e', 'E']) {
        Some(at) => (&text[..at], Some(&text[at + 1..])),
        None => (text, None),
    }
}

/// `YYYY-MM-DD`, or that with a time: enough to tell Yams' timestamps from text.
fn is_timestamp(text: &str) -> bool {
    let bytes = text.as_bytes();
    let digits = |range: std::ops::Range<usize>| {
        bytes
            .get(range)
            .is_some_and(|part| part.iter().all(u8::is_ascii_digit))
    };
    if bytes.len() == 10 {
        return digits(0..4)
            && bytes[4] == b'-'
            && digits(5..7)
            && bytes[7] == b'-'
            && digits(8..10);
    }
    // The long form: date, `T`/`t`/spaces, `h?h:mm:ss`, fraction, zone.
    digits(0..4) && bytes.get(4) == Some(&b'-') && text.contains(':') && {
        let rest = &text[5..];
        let date_end = rest.find(['T', 't', ' ', '\t']).unwrap_or(rest.len());
        let (month, day) = rest[..date_end].split_once('-').unwrap_or(("", ""));
        (1..=2).contains(&month.len())
            && (1..=2).contains(&day.len())
            && month.bytes().chain(day.bytes()).all(|b| b.is_ascii_digit())
            && date_end < rest.len()
    }
}

/// Yams' `Int.construct`: `_` ignored, then a radix prefix, sexagesimal, or decimal.
pub(crate) fn int(text: &str) -> Option<i64> {
    let with_sign = text.replace('_', "");
    if with_sign == "0" {
        return Some(0);
    }
    let negative = with_sign.starts_with('-');
    let has_sign = negative || with_sign.starts_with('+');
    let body = if has_sign {
        &with_sign[1..]
    } else {
        &with_sign[..]
    };
    let sign = if negative { "-" } else { "" };
    for (prefix, radix) in [("0x", 16), ("0b", 2), ("0o", 8), ("0", 8)] {
        if let Some(digits) = body.strip_prefix(prefix) {
            return i64::from_str_radix(&format!("{sign}{digits}"), radix).ok();
        }
    }
    if body.contains(':') {
        return sexagesimal(
            &with_sign,
            |part| part.parse::<i64>().ok(),
            0,
            |value, part| value.checked_mul(60)?.checked_add(part),
            i64::checked_neg,
        );
    }
    with_sign.parse().ok()
}

/// Yams' `Double.construct`: `.inf`, `.nan` in any case, `_` ignored, sexagesimal, else Swift's
/// `Double(String)`.
pub(crate) fn double(text: &str) -> Option<f64> {
    match text.to_lowercase().as_str() {
        ".inf" | "+.inf" => return Some(f64::INFINITY),
        "-.inf" => return Some(f64::NEG_INFINITY),
        ".nan" => return Some(f64::NAN),
        _ => {}
    }
    let text = text.replace('_', "");
    if text.contains(':') {
        return sexagesimal(
            &text,
            |part| part.parse::<f64>().ok(),
            0.0,
            |value, part| Some(value * 60.0 + part),
            |value| Some(-value),
        );
    }
    text.parse().ok()
}

/// `1:30` is 90: base-60 parts, most significant first, with an optional sign. Overflow is
/// `None`, where Swift would trap.
fn sexagesimal<T: Copy>(
    text: &str,
    parse: impl Fn(&str) -> Option<T>,
    zero: T,
    shift_add: impl Fn(T, T) -> Option<T>,
    negate: impl Fn(T) -> Option<T>,
) -> Option<T> {
    let (negative, body) = match text.strip_prefix('-') {
        Some(body) => (true, body),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let mut value = zero;
    for part in body.split(':') {
        value = shift_add(value, parse(part)?)?;
    }
    if negative { negate(value) } else { Some(value) }
}
