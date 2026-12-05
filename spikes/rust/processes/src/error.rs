use std::collections::BTreeMap;
use std::fmt;

/// The subset of `CrampetError.Code` the `Processes` module throws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    ProcessFailed,
    Timeout,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrampetError {
    pub code: Code,
    pub message: String,
}

impl CrampetError {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for CrampetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for CrampetError {}

/// Shows each secret's value as `${secrets.NAME}`: one left-to-right pass, longest value first, as
/// in `Primitives/SecretRedaction.swift`.
#[derive(Clone, Default)]
pub struct SecretRedaction {
    replacements: Vec<(String, String)>,
}

impl SecretRedaction {
    pub fn new(secrets: &BTreeMap<String, String>) -> Self {
        let mut replacements: Vec<_> = secrets
            .iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(name, value)| (value.clone(), format!("${{secrets.{name}}}")))
            .collect();
        replacements.sort_by(|a, b| {
            b.0.chars()
                .count()
                .cmp(&a.0.chars().count())
                .then(a.1.cmp(&b.1))
        });
        Self { replacements }
    }

    pub fn is_empty(&self) -> bool {
        self.replacements.is_empty()
    }

    pub fn redacting(&self, string: &str) -> String {
        if self.replacements.is_empty() {
            return string.to_owned();
        }
        let mut redacted = String::with_capacity(string.len());
        let mut rest = string;
        while let Some(first) = rest.chars().next() {
            if let Some((value, shown)) = self
                .replacements
                .iter()
                .find(|(v, _)| rest.starts_with(v.as_str()))
            {
                redacted.push_str(shown);
                rest = &rest[value.len()..];
            } else {
                redacted.push(first);
                rest = &rest[first.len_utf8()..];
            }
        }
        redacted
    }
}

impl fmt::Debug for SecretRedaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let shown: Vec<_> = self.replacements.iter().map(|(_, shown)| shown).collect();
        f.debug_tuple("SecretRedaction").field(&shown).finish()
    }
}
