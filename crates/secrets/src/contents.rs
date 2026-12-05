//! A dotenv file's lines and the `NAME=value` entries among them.
//!
//! - Blank lines and lines starting with `#` are comments; `export ` before a name is allowed.
//! - A value is bare (up to a ` #` comment, trimmed), in single quotes (literal), or in double
//!   quotes (with `\n`, `\r`, `\t`, `\"` and `\\` escapes). It ends with its line.
//! - When a name appears twice, the last one wins.
//!
//! Errors name a line by its number, never its text, which may hold a secret.

use std::collections::BTreeMap;
use std::fmt;

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use crampet_projects::VariableName;

pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) value: String,
    /// Its index in `lines`.
    pub(crate) line: usize,
}

pub(crate) struct Contents {
    lines: Vec<String>,
    pub(crate) entries: Vec<Entry>,
}

/// Why a line isn't an entry. Never holds the line's text.
struct Problem(&'static str);

impl Contents {
    /// `source` is what errors call the file. Fails with `CONFIG_INVALID` for a line that's
    /// neither a comment nor `NAME=value`.
    pub(crate) fn new(text: &str, source: &str) -> Result<Self, CrampetError> {
        let mut lines = split_lines(text);
        if lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        let mut entries = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            match Entry::parse(line, index) {
                Ok(Some(entry)) => entries.push(entry),
                Ok(None) => {}
                Err(Problem(message)) => {
                    return Err(CrampetError::new(
                        Code::ConfigInvalid,
                        format!("{source}:{}: {message}", index + 1),
                    )
                    .with_hint("Write one NAME=value per line; quote a value with spaces or #"));
                }
            }
        }
        Ok(Self { lines, entries })
    }

    /// The value of every name, the last one where a name appears twice.
    pub(crate) fn values(&self) -> BTreeMap<String, String> {
        self.entries
            .iter()
            .map(|entry| (entry.name.clone(), entry.value.clone()))
            .collect()
    }

    /// The values that are set: an empty one is unset, as an env var a pipeline expands to "".
    pub(crate) fn set(&self) -> BTreeMap<String, String> {
        let mut values = self.values();
        values.retain(|_, value| !value.is_empty());
        values
    }

    /// The file's text with `values` set: a name already there keeps its first line (later ones
    /// go), a new one is added at the end; comments and other entries stay as they are.
    pub(crate) fn text_setting(&self, values: &[(String, String)]) -> String {
        let mut lines = self.lines.clone();
        let mut removed = Vec::new();
        let mut added = Vec::new();
        for (name, value) in values {
            let assignment = format!("{name}={}", dotenv_quoted(value));
            let found: Vec<usize> = self
                .entries
                .iter()
                .filter(|entry| &entry.name == name)
                .map(|entry| entry.line)
                .collect();
            if let Some((&first, later)) = found.split_first() {
                lines[first] = assignment;
                removed.extend_from_slice(later);
            } else {
                added.push(assignment);
            }
        }
        lines
            .into_iter()
            .enumerate()
            .filter(|(index, _)| !removed.contains(index))
            .map(|(_, line)| line)
            .chain(added)
            .map(|line| line + "\n")
            .collect()
    }
}

/// Names only, so logs and test failures can't leak a value.
impl fmt::Debug for Contents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.entries.iter().map(|e| e.name.as_str()).collect();
        write!(f, "EnvironmentFile.Contents(names: {names:?})")
    }
}

impl Entry {
    /// `None` for a blank line or a comment.
    fn parse(text: &str, line: usize) -> Result<Option<Self>, Problem> {
        let mut rest = text.trim_start_matches([' ', '\t']);
        if rest.is_empty() || rest.starts_with('#') {
            return Ok(None);
        }
        if let Some(after) = rest.strip_prefix("export ") {
            rest = after;
        }
        let Some((name, value)) = rest.split_once('=') else {
            return Err(Problem("expected NAME=value"));
        };
        let name = name.trim_matches(is_whitespace);
        if !name.is_variable_name() {
            return Err(Problem(
                "a name is letters, digits and _, and doesn't start with a digit",
            ));
        }
        Ok(Some(Self {
            name: name.to_owned(),
            value: dotenv_value(value)?,
            line,
        }))
    }
}

/// Swift's `String.split(whereSeparator: \.isNewline)` keeping empty lines: `\r\n` is one
/// separator, and every `Character.isNewline` is one (LF, CR, VT, FF, NEL, LS, PS).
fn split_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if is_newline(character) {
            if character == '\r' && characters.peek() == Some(&'\n') {
                characters.next();
            }
            lines.push(std::mem::take(&mut current));
        } else {
            current.push(character);
        }
    }
    lines.push(current);
    lines
}

pub(crate) fn is_newline(character: char) -> bool {
    matches!(
        character,
        '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// Foundation's `.whitespaces`: horizontal space (a line holds no newline).
fn is_whitespace(character: char) -> bool {
    character.is_whitespace() && !is_newline(character)
}

fn dotenv_value(text: &str) -> Result<String, Problem> {
    let text = text.trim_start_matches([' ', '\t']);
    let Some(quote) = text.chars().next().filter(|c| *c == '"' || *c == '\'') else {
        let end = text.find(" #").unwrap_or(text.len());
        return Ok(text[..end].trim_matches(is_whitespace).to_owned());
    };
    let mut value = String::new();
    let mut characters = text[1..].char_indices().map(|(i, c)| (i + 1, c)).peekable();
    let mut closing = None;
    while let Some((index, character)) = characters.next() {
        if character == quote {
            closing = Some(index);
            break;
        }
        if quote == '"'
            && character == '\\'
            && let Some((_, escaped)) = characters.next()
        {
            match escaped {
                'n' => value.push('\n'),
                'r' => value.push('\r'),
                't' => value.push('\t'),
                '"' | '\\' => value.push(escaped),
                other => {
                    value.push('\\');
                    value.push(other);
                }
            }
            continue;
        }
        value.push(character);
    }
    let Some(closing) = closing else {
        return Err(Problem(if quote == '"' {
            "a quoted value has no closing \""
        } else {
            "a quoted value has no closing '"
        }));
    };
    let after = text[closing + 1..].trim_matches(is_whitespace);
    if !(after.is_empty() || after.starts_with('#')) {
        return Err(Problem("unexpected text after a quoted value"));
    }
    Ok(value)
}

/// As a dotenv value: bare when it reads back the same, else in double quotes with escapes.
fn dotenv_quoted(value: &str) -> String {
    let plain = !value.is_empty() && !value.contains([' ', '\t', '#', '"', '\'', '\\', '\n', '\r']);
    if plain {
        return value.to_owned();
    }
    let mut quoted = String::from("\"");
    for character in value.chars() {
        match character {
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}
