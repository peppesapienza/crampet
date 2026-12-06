use std::time::Duration;

/// The `result` line: outcome, cost and usage of the whole turn.
#[derive(Debug, Clone, PartialEq)]
pub struct ClaudeCodeResult {
    pub session_id: String,
    pub subtype: Option<Subtype>,
    pub is_error: bool,
    /// The final answer's text, or the error message.
    pub text: Option<String>,
    /// The JSON answer when the turn had an output schema.
    pub structured_output: Option<Vec<u8>>,
    pub cost_usd: f64,
    pub turns: i64,
    pub duration: Duration,
    pub usage: Usage,
    /// Why the turn stopped, when Claude Code says.
    pub terminal_reason: Option<TerminalReason>,
    /// Tool calls Claude Code refused, e.g. a built-in tool the role isn't allowed.
    pub permission_denials: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Usage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_creation_input_tokens: i64,
    pub cache_read_input_tokens: i64,
}

macro_rules! open_set {
    ($(#[$doc:meta])* $name:ident { $($constant:ident => $raw:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(::std::borrow::Cow<'static, str>);

        impl $name {
            $(pub const $constant: Self = Self(::std::borrow::Cow::Borrowed($raw));)*

            pub fn new(raw: impl Into<String>) -> Self {
                Self(::std::borrow::Cow::Owned(raw.into()))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

pub(crate) use open_set;

open_set!(
    /// How the turn ended. Open-ended: a newer Claude Code may report others.
    Subtype {
        SUCCESS => "success",
        ERROR_MAX_TURNS => "error_max_turns",
        ERROR_MAX_BUDGET_USD => "error_max_budget_usd",
        ERROR_DURING_EXECUTION => "error_during_execution",
    }
);

open_set!(
    /// Why the turn stopped. Open-ended: a newer Claude Code may report others.
    TerminalReason {
        COMPLETED => "completed",
        API_ERROR => "api_error",
    }
);
