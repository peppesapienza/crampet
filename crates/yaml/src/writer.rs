//! A canonical writer of one of Crampet's YAML files: it appends lines in a fixed layout, and
//! spells scalars so that the strict reader reads them back unchanged. The flow file's and
//! `crampet.yaml`'s writers decide the layout and each value's spelling; this has the pieces.

use std::fmt::Write as _;

/// Lines of a file being written. Files Crampet writes use LF, whatever the OS.
#[derive(Debug, Clone, Default)]
pub struct Writer {
    pub lines: Vec<String>,
}

/// Words some YAML readers take for booleans or null.
const RESERVED_WORDS: [&str; 9] = ["true", "false", "yes", "no", "on", "off", "y", "n", "null"];

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    /// The file: each line, then a newline.
    pub fn text(&self) -> String {
        self.lines.join("\n") + "\n"
    }

    /// `key:` at `level` (two spaces each), followed by `value` when there is one.
    pub fn line(&mut self, level: usize, key: &str, value: Option<&str>) {
        let value = value.map_or(String::new(), |value| format!(" {value}"));
        self.lines
            .push(format!("{}{key}:{value}", "  ".repeat(level)));
    }

    /// `- key: value` at `level`: the first line of a list item, whose other keys go one level
    /// deeper.
    pub fn item(&mut self, level: usize, key: &str, value: &str) {
        self.lines
            .push(format!("{}- {key}: {value}", "  ".repeat(level)));
    }

    // Flow-style collections

    /// `{ key: value, … }`; the values are already spelled.
    pub fn map<K: AsRef<str>, V: AsRef<str>>(pairs: &[(K, V)]) -> String {
        let pairs: Vec<String> = pairs
            .iter()
            .map(|(key, value)| format!("{}: {}", key.as_ref(), value.as_ref()))
            .collect();
        format!("{{ {} }}", pairs.join(", "))
    }

    /// `[item, …]`; the items are already spelled.
    pub fn list<S: AsRef<str>>(items: &[S]) -> String {
        let items: Vec<&str> = items.iter().map(AsRef::as_ref).collect();
        format!("[{}]", items.join(", "))
    }

    // Scalars

    /// `text` unquoted when plain YAML reads it back as the same text, else quoted.
    pub fn plain(text: &str) -> String {
        Self::spelled(text, false)
    }

    /// `text` unquoted when plain YAML inside a flow collection reads it back as the same text,
    /// else quoted.
    pub fn flow_plain(text: &str) -> String {
        Self::spelled(text, true)
    }

    /// Inside a flow collection (`in_flow`) commas would end the value, so there they need
    /// quotes. Letters and numbers are Unicode's, as Swift's `Character.isLetter`/`isNumber`.
    fn spelled(text: &str, in_flow: bool) -> String {
        let punctuation = if in_flow {
            " _.'/()@+-?!&"
        } else {
            " _.,'/()@+-?!&"
        };
        let is_plain = text
            .chars()
            .next()
            .is_some_and(|first| first.is_alphabetic() || first == '_')
            && !text.ends_with(' ')
            && text
                .chars()
                .all(|c| c.is_alphabetic() || c.is_numeric() || punctuation.contains(c))
            && !text.contains("  ")
            && !RESERVED_WORDS.contains(&text.to_lowercase().as_str());
        if is_plain {
            text.to_owned()
        } else {
            Self::quoted(text)
        }
    }

    /// A YAML double-quoted scalar (JSON-style escapes).
    pub fn quoted(text: &str) -> String {
        let mut result = String::with_capacity(text.len() + 2);
        result.push('"');
        for c in text.chars() {
            match c {
                '"' => result.push_str("\\\""),
                '\\' => result.push_str("\\\\"),
                '\n' => result.push_str("\\n"),
                '\t' => result.push_str("\\t"),
                '\r' => result.push_str("\\r"),
                c if (c as u32) < 0x20 || c as u32 == 0x7F => {
                    let _ = write!(result, "\\u{:04X}", c as u32);
                }
                c => result.push(c),
            }
        }
        result.push('"');
        result
    }
}
