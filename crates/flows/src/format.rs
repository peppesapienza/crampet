//! The parts of the flow file's vocabulary that no model type spells: keys M1 doesn't read yet,
//! and keywords the reader and the canonical writer share.

use crampet_primitives::error::Code;
use crampet_primitives::{Keyword, permission};
use crampet_yaml::{Format, LaterKeys, NamedItems};

use crate::step::{AlertResponse, keywords};

/// How the reader names the file and its errors: by step id inside a step.
pub(crate) const FILE: Format = Format::new(
    "flow",
    Code::FlowInvalid,
    Some(NamedItems::new("steps", "id", "step")),
);

const LATER_HINT: &str = "M1 reads the core of the flow format (D13, docs/04-flow-format.md)";

// Keys of the v0 format that M1 doesn't read yet (D13): they get "not supported yet" rather than
// "unknown key".
pub(crate) const LATER_FLOW_KEYS: LaterKeys = LaterKeys::new(&["platforms", "meta"], LATER_HINT);
pub(crate) const LATER_PRECONDITION_KEYS: LaterKeys =
    LaterKeys::new(&["deepLink", "onFlowStart", "onFlowComplete"], LATER_HINT);
/// `when`, and the actions.
pub(crate) const LATER_STEP_KEYS: LaterKeys = LaterKeys::new(
    &[
        "when",
        "longPressOn",
        "doubleTapOn",
        "eraseText",
        "scroll",
        "swipe",
        "back",
        "pressKey",
        "openLink",
        "takeScreenshot",
    ],
    LATER_HINT,
);
/// Per-platform selector overrides: each `Platform` and its fallbacks (checked by a test).
pub(crate) const OVERRIDE_KEYS: [&str; 6] = [
    "ios",
    "iosFallbacks",
    "android",
    "androidFallbacks",
    "web",
    "webFallbacks",
];
pub(crate) const OVERRIDES: LaterKeys = LaterKeys::new(&OVERRIDE_KEYS, LATER_HINT);

/// How `preconditions.permissions` spells a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PermissionGrant {
    Allow,
    Deny,
    /// Not decided: the app prompts on first use.
    Reset,
}

keywords!(PermissionGrant { Allow => "allow", Deny => "deny", Reset => "reset" });

impl From<permission::State> for PermissionGrant {
    fn from(state: permission::State) -> Self {
        match state {
            permission::State::Granted => Self::Allow,
            permission::State::Denied => Self::Deny,
            permission::State::NotDetermined => Self::Reset,
        }
    }
}

impl From<PermissionGrant> for permission::State {
    fn from(grant: PermissionGrant) -> Self {
        match grant {
            PermissionGrant::Allow => Self::Granted,
            PermissionGrant::Deny => Self::Denied,
            PermissionGrant::Reset => Self::NotDetermined,
        }
    }
}

/// `handleAlert`'s `action`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AlertAction {
    Accept,
    Dismiss,
    Tap,
}

keywords!(AlertAction { Accept => "accept", Dismiss => "dismiss", Tap => "tap" });

impl From<&AlertResponse> for AlertAction {
    fn from(response: &AlertResponse) -> Self {
        match response {
            AlertResponse::Accept => Self::Accept,
            AlertResponse::Dismiss => Self::Dismiss,
            AlertResponse::Tap(_) => Self::Tap,
        }
    }
}

#[cfg(test)]
mod tests {
    use crampet_primitives::{Keyword, Platform};

    #[test]
    fn overrides_are_each_platform_and_its_fallbacks() {
        // Given every platform
        let expected: Vec<String> = Platform::ALL
            .iter()
            .flat_map(|platform| {
                let name = platform.as_str();
                [name.to_owned(), format!("{name}Fallbacks")]
            })
            .collect();

        // When / Then each has its override keys
        assert_eq!(super::OVERRIDE_KEYS.to_vec(), expected);
    }
}
