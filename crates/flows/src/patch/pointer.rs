use std::fmt;

use crampet_primitives::CrampetError;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::flow::flow_invalid;
use crate::step::StepId;

/// A JSON Pointer (RFC 6901) into the flow file's data, where a step is named by its id, never by
/// its position: `/steps/{id=s4}/tapOn/selector`. Other lists take an index, or `-` for the end:
/// `/steps/{id=s1}/tapOn/fallbacks/0`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Pointer {
    /// Unescaped: `["steps", "{id=s4}", "tapOn", "selector"]`; empty for the whole flow.
    pub tokens: Vec<String>,
}

impl Pointer {
    pub fn from_tokens(tokens: Vec<String>) -> Self {
        Self { tokens }
    }

    /// `FLOW_INVALID` when `text` isn't a JSON Pointer.
    pub fn parse(text: &str) -> Result<Self, CrampetError> {
        if text.is_empty() {
            return Ok(Self::from_tokens(Vec::new()));
        }
        let Some(rest) = text.strip_prefix('/') else {
            return Err(flow_invalid(format!(
                "`{text}` isn't a JSON Pointer: it starts with `/`"
            )));
        };
        rest.split('/')
            .map(|token| {
                unescape(token).ok_or_else(|| {
                    flow_invalid(format!(
                        "`{text}` isn't a JSON Pointer: `~` is escaped as `~0`, `/` as `~1`"
                    ))
                })
            })
            .collect::<Result<_, _>>()
            .map(Self::from_tokens)
    }

    /// `/steps/{id=…}` followed by `tokens`.
    pub fn step(id: &str, tokens: &[&str]) -> Self {
        let mut all = vec!["steps".to_owned(), format!("{{id={id}}}")];
        all.extend(tokens.iter().map(|token| (*token).to_owned()));
        Self::from_tokens(all)
    }

    /// The step it's in or names: `s4` for `/steps/{id=s4}/tapOn`.
    pub fn step_id(&self) -> Option<StepId> {
        match &self.tokens[..] {
            [steps, token, ..] if steps == "steps" => Self::step_id_of(token),
            _ => None,
        }
    }

    /// Its tokens inside `step`: `["tapOn"]` for `/steps/{id=s4}/tapOn`, empty when it names
    /// the step itself.
    pub fn tokens_in_step(&self) -> Option<&[String]> {
        self.step_id().map(|_| &self.tokens[2..])
    }

    /// `s4` for the token `{id=s4}`.
    pub(crate) fn step_id_of(token: &str) -> Option<StepId> {
        token
            .strip_prefix("{id=")
            .and_then(|rest| rest.strip_suffix('}'))
            .map(|id| StepId(id.to_owned()))
    }
}

/// `~0` is `~` and `~1` is `/`; any other `~` makes it invalid.
fn unescape(token: &str) -> Option<String> {
    let mut result = String::new();
    let mut characters = token.chars();
    while let Some(character) = characters.next() {
        if character != '~' {
            result.push(character);
            continue;
        }
        match characters.next() {
            Some('0') => result.push('~'),
            Some('1') => result.push('/'),
            _ => return None,
        }
    }
    Some(result)
}

impl fmt::Display for Pointer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for token in &self.tokens {
            write!(f, "/{}", token.replace('~', "~0").replace('/', "~1"))?;
        }
        Ok(())
    }
}

impl Serialize for Pointer {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Pointer {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(|error| serde::de::Error::custom(error.message))
    }
}
