//! The JSON shapes Swift's `Codable` gives the Foundation types this context's values hold, so a
//! snapshot, a trace or a crash report reads and writes as the Swift build's session files do
//! (13 §2). Each is a `#[serde(with = …)]` module. Dates and durations are primitives'
//! (`crampet_primitives::wire`): other contexts' values hold them too.

pub use crampet_primitives::wire::{iso8601, swift_duration};

/// A local file as a `file://` URL, the way Foundation's `JSONEncoder` writes a file `URL`
/// (`file:///tmp/a%20b/report.ips`): its path percent-encoded outside RFC 3986's path
/// characters. Windows paths are written with forward slashes after a leading `/`.
pub mod file_url {
    use std::fmt::Write as _;
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Deserializer, Serializer};

    /// What Foundation's `urlPathAllowed` leaves as it is.
    fn is_allowed(byte: u8) -> bool {
        byte.is_ascii_alphanumeric() || b"!$&'()*+,-./:;=@_~".contains(&byte)
    }

    pub fn format(path: &Path) -> String {
        let path = path.to_string_lossy().replace('\\', "/");
        let mut url = String::from("file://");
        if !path.starts_with('/') {
            url.push('/');
        }
        for byte in path.bytes() {
            if is_allowed(byte) {
                url.push(char::from(byte));
            } else {
                let _ = write!(url, "%{byte:02X}");
            }
        }
        url
    }

    pub fn parse(raw: &str) -> Option<PathBuf> {
        let encoded = raw.strip_prefix("file://")?;
        let mut bytes = Vec::with_capacity(encoded.len());
        let mut rest = encoded.as_bytes();
        while let Some((&first, tail)) = rest.split_first() {
            if first == b'%' {
                let hex = std::str::from_utf8(tail.get(..2)?).ok()?;
                bytes.push(u8::from_str_radix(hex, 16).ok()?);
                rest = &tail[2..];
            } else {
                bytes.push(first);
                rest = tail;
            }
        }
        let path = String::from_utf8(bytes).ok()?;
        // `/C:/…` is a Windows drive path.
        let path = match path.as_bytes() {
            [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() && cfg!(windows) => {
                path[1..].to_owned()
            }
            _ => path,
        };
        Some(PathBuf::from(path))
    }

    pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&format(path))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        let raw = String::deserialize(deserializer)?;
        parse(&raw).ok_or_else(|| serde::de::Error::custom(format!("not a file URL: {raw}")))
    }
}

use std::fmt::Write as _;

/// `String.debugDescription`: double-quoted, with `\`, `"` and `'` escaped, `\0 \t \n \r`, and
/// other ASCII control characters as `\u{XX}`; everything else as it is.
pub(crate) fn swift_debug_quoted(string: &str) -> String {
    let mut quoted = String::from("\"");
    for character in string.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '\'' => quoted.push_str("\\'"),
            '"' => quoted.push_str("\\\""),
            '\0' => quoted.push_str("\\0"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            c if c.is_ascii_control() => {
                let _ = write!(quoted, "\\u{{{:02X}}}", u32::from(c));
            }
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}
