use std::borrow::Cow;
use std::fmt;

/// A Claude model for `--model`: an alias Claude Code resolves (`sonnet`) or a full id
/// (`claude-sonnet-5-5`); any alias or id Claude Code accepts.
///
/// An alias resolves to the latest model of that family for the account (the chosen id is in
/// `system/init`). Crampet's defaults are aliases, so a new model needs a Claude Code update, not
/// a Crampet release; a project pins a full id in `crampet.yaml` for a fixed model.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ClaudeModel(Cow<'static, str>);

impl ClaudeModel {
    pub const SONNET: Self = Self(Cow::Borrowed("sonnet"));
    pub const HAIKU: Self = Self(Cow::Borrowed("haiku"));
    pub const OPUS: Self = Self(Cow::Borrowed("opus"));

    pub fn new(raw: impl Into<String>) -> Self {
        Self(Cow::Owned(raw.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ClaudeModel {
    fn from(raw: &str) -> Self {
        Self::new(raw)
    }
}

impl fmt::Display for ClaudeModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
