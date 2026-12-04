//! Composing a file into a `Node` tree from saphyr-parser's events, as Yams' `compose` does over
//! libyaml's: one document, aliases replaced by their anchored node, duplicate keys refused.

use std::collections::HashMap;

use saphyr_parser::{Event, Parser, ScalarStyle as Style, Span, Tag as ParsedTag};

use crate::node::{Mark, Node, NodeKind, ScalarStyle};
use crate::read_error::ReadError;

/// The file's one document, or `None` when it has none (empty, or only comments).
pub(crate) fn compose(yaml: &str) -> Result<Option<Node>, ReadError> {
    Composer::new(yaml).document()
}

struct Composer<'input> {
    parser: Parser<'input, saphyr_parser::StrInput<'input>>,
    /// The source's characters: a span's index counts characters, and a collection's style is
    /// read off its first one (`{`, `[`).
    chars: Vec<char>,
    anchors: HashMap<usize, Node>,
}

fn mark(span: &Span) -> Mark {
    Mark {
        line: span.start.line(),
        column: span.start.col() + 1,
    }
}

fn invalid(problem: impl std::fmt::Display, mark: Option<Mark>) -> ReadError {
    ReadError::syntax(format!("This isn't valid YAML: {problem}"), mark)
}

impl<'input> Composer<'input> {
    fn new(yaml: &'input str) -> Self {
        Self {
            parser: Parser::new_from_str(yaml),
            chars: yaml.chars().collect(),
            anchors: HashMap::new(),
        }
    }

    fn next(&mut self) -> Result<(Event<'input>, Span), ReadError> {
        match self.parser.next_event() {
            Some(Ok(event)) => Ok(event),
            Some(Err(error)) => {
                let at = error.marker();
                Err(invalid(
                    error.info(),
                    Some(Mark {
                        line: at.line(),
                        column: at.col() + 1,
                    }),
                ))
            }
            None => Err(invalid("unexpected end of stream", None)),
        }
    }

    fn document(mut self) -> Result<Option<Node>, ReadError> {
        loop {
            match self.next()? {
                (Event::StreamStart, _) => {}
                (Event::StreamEnd, _) => return Ok(None),
                (Event::DocumentStart(_), _) => break,
                (event, span) => {
                    return Err(invalid(format!("unexpected {event:?}"), Some(mark(&span))));
                }
            }
        }
        let (event, span) = self.next()?;
        let root = self.node(event, span)?;
        loop {
            match self.next()? {
                (Event::DocumentEnd, _) => {}
                (Event::StreamEnd, _) => return Ok(Some(root)),
                (_, span) => return Err(invalid("but found another document", Some(mark(&span)))),
            }
        }
    }

    fn node(&mut self, event: Event<'input>, span: Span) -> Result<Node, ReadError> {
        let at = mark(&span);
        let (node, anchor) = match event {
            Event::Alias(anchor) => {
                return self
                    .anchors
                    .get(&anchor)
                    .cloned()
                    .ok_or_else(|| invalid("found undefined alias", Some(at)));
            }
            Event::Scalar(text, style, anchor, tag) => {
                let style = match style {
                    Style::Plain => ScalarStyle::Plain,
                    Style::SingleQuoted => ScalarStyle::SingleQuoted,
                    Style::DoubleQuoted => ScalarStyle::DoubleQuoted,
                    Style::Literal => ScalarStyle::Literal,
                    Style::Folded => ScalarStyle::Folded,
                };
                let kind = NodeKind::Scalar {
                    text: text.into_owned(),
                    style,
                };
                (
                    Node {
                        kind,
                        mark: Some(at),
                        tag: tag.map(|t| name(&t)),
                    },
                    anchor,
                )
            }
            Event::SequenceStart(anchor, tag) => {
                let flow = self.chars.get(span.start.index()) == Some(&'[');
                let mut items = Vec::new();
                loop {
                    match self.next()? {
                        (Event::SequenceEnd, _) => break,
                        (event, span) => items.push(self.node(event, span)?),
                    }
                }
                let kind = NodeKind::Sequence { items, flow };
                (
                    Node {
                        kind,
                        mark: Some(at),
                        tag: tag.map(|t| name(&t)),
                    },
                    anchor,
                )
            }
            Event::MappingStart(anchor, tag) => {
                let flow = self.chars.get(span.start.index()) == Some(&'{');
                let mut pairs = Vec::new();
                loop {
                    match self.next()? {
                        (Event::MappingEnd, _) => break,
                        (event, span) => {
                            let key = self.node(event, span)?;
                            let (event, span) = self.next()?;
                            pairs.push((key, self.node(event, span)?));
                        }
                    }
                }
                check_duplicates(&pairs)?;
                let kind = NodeKind::Mapping { pairs, flow };
                (
                    Node {
                        kind,
                        mark: Some(at),
                        tag: tag.map(|t| name(&t)),
                    },
                    anchor,
                )
            }
            event => return Err(invalid(format!("unexpected {event:?}"), Some(at))),
        };
        if anchor != 0 {
            self.anchors.insert(anchor, node.clone());
        }
        Ok(node)
    }
}

fn name(tag: &ParsedTag) -> String {
    format!("{}{}", tag.handle, tag.suffix)
}

/// Yams refuses a mapping with two equal keys (same text and resolved tag), naming each such key
/// in order and locating the first occurrence of the first one.
fn check_duplicates(pairs: &[(Node, Node)]) -> Result<(), ReadError> {
    let mut duplicates: Vec<&Node> = Vec::new();
    for (index, (key, _)) in pairs.iter().enumerate() {
        let same = |other: &Node| other.string() == key.string() && other.tag() == key.tag();
        if key.string().is_some()
            && !duplicates.iter().any(|seen| same(seen))
            && pairs[index + 1..].iter().any(|(other, _)| same(other))
        {
            duplicates.push(key);
        }
    }
    duplicates.sort_by(|a, b| a.string().cmp(&b.string()));
    let Some(first) = duplicates.first() else {
        return Ok(());
    };
    let names: Vec<&str> = duplicates.iter().filter_map(|key| key.string()).collect();
    Err(ReadError::syntax(
        format!("`{}` appears twice in the same mapping", names.join("`, `")),
        first.mark,
    ))
}
