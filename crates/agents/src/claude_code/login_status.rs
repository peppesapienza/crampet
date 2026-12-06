//! `ClaudeCodeCLI+LoginStatus.swift`.

use serde::Deserialize;

use crate::claude_code::result::open_set;

/// What `claude auth status` reports for the config directory.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LoginStatus {
    pub is_logged_in: bool,
    /// `None` when there's no login.
    pub method: Option<Method>,
    /// The account's email, for display only (ADR-0017); `None` when Claude Code doesn't say.
    pub email: Option<String>,
    pub plan: Option<Plan>,
}

open_set!(
    /// How Claude Code is signed in. Open-ended: a newer Claude Code may report others.
    Method {
        CLAUDE_AI => "claude.ai",
        CONSOLE => "console",
    }
);

open_set!(
    /// A Claude plan, as `subscriptionType` names it (`max`, `pro`, …). Open-ended.
    Plan {}
);

impl Plan {
    /// `Claude Max` for `max`: what Settings and `crampet auth status` show.
    pub fn title(&self) -> String {
        let name = self
            .as_str()
            .replace('_', " ")
            .split(' ')
            .filter(|word| !word.is_empty())
            .map(|word| {
                let mut characters = word.chars();
                characters.next().map_or_else(String::new, |first| {
                    first.to_uppercase().chain(characters).collect()
                })
            })
            .collect::<Vec<_>>()
            .join(" ");
        if name.to_lowercase().starts_with("claude") {
            name
        } else {
            format!("Claude {name}")
        }
    }
}

impl LoginStatus {
    pub fn new(is_logged_in: bool, method: Option<Method>) -> Self {
        Self {
            is_logged_in,
            method,
            email: None,
            plan: None,
        }
    }

    pub(crate) fn from_status_json(json: &[u8]) -> Option<Self> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Status {
            logged_in: bool,
            auth_method: Option<String>,
            email: Option<String>,
            subscription_type: Option<String>,
        }
        let status: Status = serde_json::from_slice(json).ok()?;
        let present =
            |value: Option<String>| value.filter(|value| !value.is_empty() && value != "none");
        let logged_in = status.logged_in;
        Some(Self {
            is_logged_in: logged_in,
            method: present(status.auth_method).map(Method::new),
            email: present(status.email).filter(|_| logged_in),
            plan: present(status.subscription_type)
                .filter(|_| logged_in)
                .map(Plan::new),
        })
    }
}
