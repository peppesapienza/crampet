//! A string in a flow that may contain variables.

use std::fmt;

use crampet_primitives::CrampetError;

use crate::flow::flow_invalid;

/// A string in a flow that may contain variables: `test+${run.id}@example.com`,
/// `${secrets.TEST_USER_PASSWORD}`. Parsed when the flow is read, so a typo fails there; resolved
/// by the runner. `$$` is a literal `$`, and so is a `$` not followed by `{` or `$` (`$4.99`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Template {
    /// Adjacent literals are merged; there are no empty ones.
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Part {
    Literal(String),
    Variable(Variable),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Variable {
    /// `${vars.NAME}`: from `--var`, the env var `NAME` or the environment's
    /// `.crampet/env/<name>.env` (D40).
    Value(String),
    /// `${secrets.NAME}`: from `SECRET_NAME` or the environment's `.crampet/env/<name>.env` (D39,
    /// D40); never logged.
    Secret(String),
    RunId,
    RunTimestamp,
    Platform,
}

impl Template {
    /// `FLOW_INVALID` for an unterminated `${`, an unknown namespace or a bad name.
    pub fn new(string: &str) -> Result<Self, CrampetError> {
        let mut parts = Vec::new();
        let mut literal = String::new();
        let mut rest = string;
        while let Some(dollar) = rest.find('$') {
            literal.push_str(&rest[..dollar]);
            let after = &rest[dollar + 1..];
            if let Some(escaped) = after.strip_prefix('$') {
                literal.push('$');
                rest = escaped;
            } else if let Some(inside) = after.strip_prefix('{') {
                let Some(close) = inside.find('}') else {
                    return Err(flow_invalid(format!(
                        "`${{` without a closing `}}` in \"{string}\""
                    )));
                };
                if !literal.is_empty() {
                    parts.push(Part::Literal(std::mem::take(&mut literal)));
                }
                parts.push(Part::Variable(Variable::new(&inside[..close])?));
                rest = &inside[close + 1..];
            } else {
                literal.push('$');
                rest = after;
            }
        }
        literal.push_str(rest);
        if !literal.is_empty() {
            parts.push(Part::Literal(literal));
        }
        Ok(Self { parts })
    }

    pub fn literal(literal: &str) -> Self {
        Self {
            parts: if literal.is_empty() {
                Vec::new()
            } else {
                vec![Part::Literal(literal.to_owned())]
            },
        }
    }

    /// Whether any part is a secret, which may only go where Crampet never logs or matches it.
    pub fn contains_secret(&self) -> bool {
        self.parts
            .iter()
            .any(|part| matches!(part, Part::Variable(Variable::Secret(_))))
    }

    /// The string with every variable replaced by `value(variable)`.
    pub fn resolved<E>(
        &self,
        mut value: impl FnMut(&Variable) -> Result<String, E>,
    ) -> Result<String, E> {
        let mut resolved = String::new();
        for part in &self.parts {
            match part {
                Part::Literal(text) => resolved.push_str(text),
                Part::Variable(variable) => resolved.push_str(&value(variable)?),
            }
        }
        Ok(resolved)
    }
}

/// The template as written in a flow file, escaping a `$` only where it would otherwise start a
/// variable or an escape.
impl fmt::Display for Template {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut text = String::new();
        for (index, part) in self.parts.iter().enumerate() {
            match part {
                Part::Literal(literal) => {
                    let next_is_variable = index + 1 < self.parts.len();
                    let mut characters = literal.chars().peekable();
                    while let Some(character) = characters.next() {
                        text.push(character);
                        if character != '$' {
                            continue;
                        }
                        let following = characters
                            .peek()
                            .copied()
                            .or(next_is_variable.then_some('$'));
                        if matches!(following, Some('{' | '$')) {
                            text.push('$');
                        }
                    }
                }
                Part::Variable(variable) => {
                    text.push_str("${");
                    text.push_str(&variable.to_string());
                    text.push('}');
                }
            }
        }
        f.write_str(&text)
    }
}

impl Variable {
    /// `FLOW_INVALID` unless `expression` is one of the forms in docs/04-flow-format.md
    /// (Variables).
    pub(crate) fn new(expression: &str) -> Result<Self, CrampetError> {
        match expression {
            "run.id" => return Ok(Self::RunId),
            "run.timestamp" => return Ok(Self::RunTimestamp),
            "platform" => return Ok(Self::Platform),
            _ => {}
        }
        let (namespace, name) = match expression.split_once('.') {
            Some((namespace, name)) if is_variable_name(name) => (namespace, Some(name)),
            Some((namespace, _)) => (namespace, None),
            None => (expression, None),
        };
        match (namespace, name) {
            ("vars", Some(name)) => Ok(Self::Value(name.to_owned())),
            ("secrets", Some(name)) => Ok(Self::Secret(name.to_owned())),
            _ => Err(
                flow_invalid(format!("`${{{expression}}}` isn't a variable")).with_hint(
                    "Use ${vars.NAME}, ${secrets.NAME}, ${run.id}, ${run.timestamp} or ${platform}",
                ),
            ),
        }
    }
}

/// The expression inside `${…}`.
impl fmt::Display for Variable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(name) => write!(f, "vars.{name}"),
            Self::Secret(name) => write!(f, "secrets.{name}"),
            Self::RunId => f.write_str("run.id"),
            Self::RunTimestamp => f.write_str("run.timestamp"),
            Self::Platform => f.write_str("platform"),
        }
    }
}

/// `[A-Za-z_][A-Za-z0-9_]*`
fn is_variable_name(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
