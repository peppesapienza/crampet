//! Keeping secrets' values out of what leaves the process (boundary 7).

use std::fmt;

use crate::CrampetError;

/// What marks an env var, or an environment file's entry, as a secret: `SECRET_<NAME>` holds
/// `${secrets.NAME}`.
pub const SECRET_PREFIX: &str = "SECRET_";

/// The env vars holding a model provider's key, which no build gets: Xcode writes its environment
/// into build records. The other AWS variables reach builds, as a build phase may use them (#390).
pub const MODEL_KEY_VARIABLES: [&str; 2] = ["ANTHROPIC_API_KEY", "AWS_BEARER_TOKEN_BEDROCK"];

/// A value that must not be printed: an API key, a bearer token, a secret's value. `Debug` shows
/// `Secret(<redacted>)` and there is no `Display`, so logging, `{:?}` and a test failure can't
/// leak it; `expose` is the one way to the value, at the place that needs it.
#[derive(Clone, PartialEq, Eq, Hash, Default)]
pub struct Secret<T>(T);

impl<T> Secret<T> {
    pub fn new(value: T) -> Self {
        Self(value)
    }

    pub fn expose(&self) -> &T {
        &self.0
    }

    pub fn into_exposed(self) -> T {
        self.0
    }
}

impl<T> From<T> for Secret<T> {
    fn from(value: T) -> Self {
        Self(value)
    }
}

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// Shows each of a set of secrets' values as `${secrets.NAME}` wherever it appears in a string,
/// so text that may have been typed or echoed can leave the process (boundary 7). The one
/// implementation: `Snapshot` and every `LoggedEvent` use it.
///
/// Build it once, apply it to many strings. Matching is a single left-to-right pass where the
/// longest value wins, so a secret containing another is replaced whole and a replacement is
/// never rescanned.
#[derive(Clone, Default)]
pub struct SecretRedaction {
    /// Values longest first, with the text that stands for each.
    replacements: Vec<Replacement>,
}

#[derive(Clone)]
struct Replacement {
    value: String,
    shown: String,
}

impl SecretRedaction {
    /// Redacting nothing: `redacting` returns its argument.
    pub fn none() -> Self {
        Self::default()
    }

    /// From secrets' names and values. Empty values are skipped: they would match everywhere.
    pub fn new<K: AsRef<str>, V: AsRef<str>>(secrets: impl IntoIterator<Item = (K, V)>) -> Self {
        Self::sorted(
            secrets
                .into_iter()
                .filter(|(_, value)| !value.as_ref().is_empty())
                .map(|(name, value)| Replacement {
                    value: value.as_ref().to_owned(),
                    shown: format!("${{secrets.{}}}", name.as_ref()),
                })
                .collect(),
        )
    }

    fn sorted(mut replacements: Vec<Replacement>) -> Self {
        // Equal lengths sort by name, then value, so the result doesn't depend on the input's order.
        replacements.sort_by(|a, b| {
            b.value
                .chars()
                .count()
                .cmp(&a.value.chars().count())
                .then_with(|| a.shown.cmp(&b.shown))
                .then_with(|| a.value.cmp(&b.value))
        });
        Self { replacements }
    }

    /// Also matching each value longer than `length` the way a tool prints it cut short: its
    /// first `length` characters then `marker`, shown as `${secrets.NAME}` then `marker`.
    #[must_use]
    pub fn matching_truncations(&self, length: usize, marker: &str) -> Self {
        let truncated = self
            .replacements
            .iter()
            .filter(|replacement| replacement.value.chars().count() > length)
            .map(|replacement| Replacement {
                value: replacement.value.chars().take(length).collect::<String>() + marker,
                shown: replacement.shown.clone() + marker,
            });
        Self::sorted(self.replacements.iter().cloned().chain(truncated).collect())
    }

    /// Redacting what either does.
    #[must_use]
    pub fn joined(&self, other: &Self) -> Self {
        let mut all = self.replacements.clone();
        all.extend(other.replacements.iter().cloned());
        let mut joined = Self::sorted(all);
        joined
            .replacements
            .dedup_by(|a, b| a.value == b.value && a.shown == b.shown);
        joined
    }

    /// Each value with the text shown for it, for the one place that hands a redaction to another
    /// process of the user's (ADR-0020); `from_exposed` is its other end.
    pub fn exposed(&self) -> impl Iterator<Item = (&str, &str)> {
        self.replacements
            .iter()
            .map(|replacement| (replacement.value.as_str(), replacement.shown.as_str()))
    }

    pub fn from_exposed(replacements: impl IntoIterator<Item = (String, String)>) -> Self {
        Self::sorted(
            replacements
                .into_iter()
                .filter(|(value, _)| !value.is_empty())
                .map(|(value, shown)| Replacement { value, shown })
                .collect(),
        )
    }

    /// Whether there is nothing to redact, so callers can skip rebuilding what they would map.
    pub fn is_empty(&self) -> bool {
        self.replacements.is_empty()
    }

    /// `string` with each secret's value replaced by `${secrets.NAME}`.
    pub fn redacting(&self, string: &str) -> String {
        if self.replacements.is_empty() {
            return string.to_owned();
        }
        let mut redacted = String::with_capacity(string.len());
        let mut rest = string;
        while let Some(first) = rest.chars().next() {
            if let Some(found) = self
                .replacements
                .iter()
                .find(|r| rest.starts_with(&r.value))
            {
                redacted += &found.shown;
                rest = &rest[found.value.len()..];
            } else {
                redacted.push(first);
                rest = &rest[first.len_utf8()..];
            }
        }
        redacted
    }

    fn placeholders(&self) -> Vec<&str> {
        let mut shown: Vec<&str> = self.replacements.iter().map(|r| r.shown.as_str()).collect();
        shown.sort_unstable();
        shown
    }
}

/// Shows the placeholders, never the values.
impl fmt::Debug for SecretRedaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretRedaction({})", self.placeholders().join(", "))
    }
}

pub trait RedactingSecrets {
    /// With the value of each of `secrets` (by name) shown as `${secrets.NAME}`; see
    /// `SecretRedaction`.
    fn redacting_secrets<K: AsRef<str>, V: AsRef<str>>(
        &self,
        secrets: impl IntoIterator<Item = (K, V)>,
    ) -> String;
}

impl RedactingSecrets for str {
    fn redacting_secrets<K: AsRef<str>, V: AsRef<str>>(
        &self,
        secrets: impl IntoIterator<Item = (K, V)>,
    ) -> String {
        SecretRedaction::new(secrets).redacting(self)
    }
}

impl CrampetError {
    /// With secrets' values shown as `${secrets.NAME}` in its message and hint, which can quote
    /// what was typed or shown. It keeps where it was made, not its cause, whose text could
    /// quote them too.
    #[must_use]
    #[track_caller]
    pub fn redacting(&self, redaction: &SecretRedaction) -> CrampetError {
        CrampetError {
            location: self.location,
            ..CrampetError::with_optional_hint(
                self.code,
                redaction.redacting(&self.message),
                self.hint.as_deref().map(|hint| redaction.redacting(hint)),
            )
        }
    }
}
