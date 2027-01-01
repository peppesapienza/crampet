//! YAML's tokens for highlighting, found line by line without parsing, so text
//! that doesn't read yet (while it's typed) still colours: keys, quoted strings, plain values and
//! comments.
//!
//! It walks grapheme clusters, so a `\r\n` is one character and a line ends at a lone `\n` only.

use std::ops::Range;

use gpui::{HighlightStyle, Hsla};
use unicode_segmentation::UnicodeSegmentation;

use crate::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Key,
    String,
    /// A number, boolean or null.
    Value,
    Comment,
}

impl Kind {
    /// The name the tests print a token by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::String => "string",
            Self::Value => "value",
            Self::Comment => "comment",
        }
    }

    pub fn color(self, theme: &Theme) -> Hsla {
        match self {
            Self::Key => theme.syntax_key(),
            Self::String => theme.syntax_string(),
            Self::Value => theme.syntax_value(),
            Self::Comment => theme.ink_subtle(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Token {
    pub kind: Kind,
    /// Byte offsets into the text.
    pub range: Range<usize>,
}

/// The tokens of `text`, line by line.
pub fn tokens(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut line_start = 0;
    let mut line: Vec<(usize, &str)> = Vec::new();
    for (offset, grapheme) in text.grapheme_indices(true) {
        if grapheme == "\n" {
            tokens.extend(Line::new(&line, offset).tokens());
            line.clear();
            line_start = offset + 1;
        } else {
            line.push((offset, grapheme));
        }
    }
    if line_start < text.len() {
        tokens.extend(Line::new(&line, text.len()).tokens());
    }
    tokens
}

/// `text`'s tokens in their colours, for a `StyledText`; the rest keeps the element's colour.
pub fn highlights(text: &str, theme: &Theme) -> Vec<(Range<usize>, HighlightStyle)> {
    tokens(text)
        .into_iter()
        .map(|token| {
            let style = HighlightStyle {
                color: Some(token.kind.color(theme)),
                ..HighlightStyle::default()
            };
            (token.range, style)
        })
        .collect()
}

/// One line's graphemes, indexed `0..len()`, where `len()` is the line's end.
struct Line<'a> {
    graphemes: &'a [(usize, &'a str)],
    end_byte: usize,
}

impl<'a> Line<'a> {
    fn new(graphemes: &'a [(usize, &'a str)], end_byte: usize) -> Self {
        Self {
            graphemes,
            end_byte,
        }
    }

    fn len(&self) -> usize {
        self.graphemes.len()
    }

    fn at(&self, index: usize) -> &str {
        self.graphemes[index].1
    }

    fn byte(&self, index: usize) -> usize {
        self.graphemes
            .get(index)
            .map_or(self.end_byte, |(offset, _)| *offset)
    }

    fn text(&self, range: Range<usize>) -> String {
        self.graphemes[range].iter().map(|(_, g)| *g).collect()
    }

    fn token(&self, kind: Kind, range: Range<usize>) -> Token {
        Token {
            kind,
            range: self.byte(range.start)..self.byte(range.end),
        }
    }

    fn tokens(&self) -> Vec<Token> {
        let mut walk = Walk {
            line: self,
            tokens: Vec::new(),
            word_start: None,
            in_flow: false,
            block_value: None,
        };
        walk.run();
        walk.tokens
    }

    /// The index after the quote that closes the one at `start`, or the line's end; `\` escapes in
    /// double quotes, a doubled `'` in single ones.
    fn closing_quote(&self, quote: &str, start: usize) -> usize {
        let mut index = start + 1;
        while index < self.len() {
            let character = self.at(index);
            let next = index + 1;
            if quote == "\"" && character == "\\" && next < self.len() {
                index = next + 1;
                continue;
            }
            if character == quote {
                if quote == "'" && next < self.len() && self.at(next) == "'" {
                    index = next + 1;
                    continue;
                }
                return next;
            }
            index = next;
        }
        self.len()
    }

    /// The plain value that fills the rest of the line from `start`, without a trailing comment
    /// or spaces; `None` when the value is quoted, a flow collection, an anchor, alias or block
    /// scalar.
    fn plain_scalar(&self, start: usize) -> Option<Range<usize>> {
        let value_start = (start..self.len()).find(|&index| self.at(index) != " ")?;
        if one_of(self.at(value_start), "\"'[{&*|>#") {
            return None;
        }
        let end = (start..self.len())
            .find(|&index| {
                self.at(index) == " " && index + 1 < self.len() && self.at(index + 1) == "#"
            })
            .unwrap_or(self.len());
        let trimmed_end = (value_start..end)
            .rev()
            .find(|&index| self.at(index) != " ")
            .map_or(end, |index| index + 1);
        Some(value_start..trimmed_end)
    }
}

struct Walk<'l, 'a> {
    line: &'l Line<'a>,
    tokens: Vec<Token>,
    word_start: Option<usize>,
    /// Inside `[…]` or `{…}`, where plain values stay uncoloured.
    in_flow: bool,
    /// Where a block mapping's value starts, after a key's `: `.
    block_value: Option<usize>,
}

impl Walk<'_, '_> {
    fn run(&mut self) {
        let line = self.line;
        let mut index = 0;
        while index < line.len() {
            if let Some(start) = self.block_value.take()
                && let Some(value) = line.plain_scalar(start)
            {
                let kind = if is_plain_value(&line.text(value.clone())) {
                    Kind::Value
                } else {
                    Kind::String
                };
                self.tokens.push(line.token(kind, value.clone()));
                if let Some(comment) = (value.end..line.len()).find(|&i| line.at(i) == "#") {
                    self.tokens
                        .push(line.token(Kind::Comment, comment..line.len()));
                }
                return;
            }
            let character = line.at(index);
            if character == "[" || character == "{" {
                self.in_flow = true;
            }
            // A quote opens a string only where a value starts: the one in `user's` doesn't.
            if (character == "\"" || character == "'")
                && self.word_start.is_none()
                && (index == 0 || one_of(line.at(index - 1), " [{,:"))
            {
                self.end_word(index);
                let end = line.closing_quote(character, index);
                self.tokens.push(line.token(Kind::String, index..end));
                index = end;
                continue;
            }
            if character == "#" && (index == 0 || line.at(index - 1) == " ") {
                self.end_word(index);
                self.tokens
                    .push(line.token(Kind::Comment, index..line.len()));
                return;
            }
            if is_word(character) {
                self.word_start.get_or_insert(index);
            } else {
                self.end_word(index);
            }
            index += 1;
        }
        self.end_word(line.len());
    }

    fn end_word(&mut self, end: usize) {
        let Some(start) = self.word_start.take() else {
            return;
        };
        let line = self.line;
        if end < line.len()
            && line.at(end) == ":"
            && (end + 1 == line.len() || line.at(end + 1) == " ")
        {
            self.tokens.push(line.token(Kind::Key, start..end));
            if !self.in_flow && end + 1 < line.len() {
                self.block_value = Some(end + 2);
            }
        } else if is_plain_value(&line.text(start..end)) {
            self.tokens.push(line.token(Kind::Value, start..end));
        }
    }
}

/// Whether `grapheme` is one of `set`'s characters.
fn one_of(grapheme: &str, set: &str) -> bool {
    let mut chars = grapheme.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if set.contains(c))
}

/// A letter, a number or one of `_-.~`, judged by the cluster's first scalar.
fn is_word(grapheme: &str) -> bool {
    one_of(grapheme, "_-.~")
        || grapheme
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c.is_numeric())
}

/// `true`, `false`, `null`, `~`, or a number, hexadecimal floats, `inf` and `nan` included.
fn is_plain_value(word: &str) -> bool {
    ["true", "false", "null", "~"].contains(&word) || is_number(word)
}

/// `Double(_:)` reads decimal and hexadecimal floats, `inf`/`infinity` and `nan`, any case, with
/// a sign; Rust's parser reads all of them but the hexadecimal ones.
fn is_number(word: &str) -> bool {
    if word.parse::<f64>().is_ok() {
        return true;
    }
    let unsigned = word.strip_prefix(['+', '-']).unwrap_or(word);
    let Some(hex) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    else {
        return false;
    };
    let (mantissa, exponent) = match hex.split_once(['p', 'P']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (hex, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let hex_digits = |part: &str| part.chars().all(|c| c.is_ascii_hexdigit());
    let mantissa_ok =
        !(whole.is_empty() && fraction.is_empty()) && hex_digits(whole) && hex_digits(fraction);
    let exponent_ok = exponent.is_none_or(|exponent| {
        let digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
    });
    mantissa_ok && exponent_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_number_words_are_plain_values() {
        // Given words that are numbers
        for word in [
            "0", "1.5", ".5", "5.", "1e5", "inf", "Infinity", "NaN", "0x10", "0x1p-2",
        ] {
            // When / Then each reads as one
            assert!(is_plain_value(word), "{word}");
        }

        // Given words that only look like them
        for word in ["1_000", "0x", "0xg", "one", "1.2.3", "0x1p"] {
            // When / Then none does
            assert!(!is_plain_value(word), "{word}");
        }
    }

    #[test]
    fn a_crlf_doesnt_break_the_line() {
        // Given two lines joined by `\r\n`
        // `\r\n` is one grapheme, not a `\n`: the text is one line.
        let text = "a: 1\r\nb: 2";

        // When they're tokenised
        let kinds: Vec<Kind> = tokens(text).into_iter().map(|token| token.kind).collect();

        // Then it's one line
        assert_eq!(kinds, [Kind::Key, Kind::String]);
    }
}
