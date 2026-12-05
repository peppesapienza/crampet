//! How to launch the app under test.

use std::collections::BTreeMap;

use crampet_primitives::CrampetError;

use crate::flow::flow_invalid;
use crate::template::Template;

/// How to launch the app under test: before a flow (`preconditions.launchApp`) or mid-flow
/// (`launchApp` step).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppLaunch {
    /// Uninstall and reinstall first, so the app starts with no data.
    pub clear_state: bool,
    /// Launch arguments, e.g. `-crampetTestMode`.
    pub arguments: Vec<Template>,
    pub environment: BTreeMap<String, Template>,
}

impl AppLaunch {
    /// `FLOW_INVALID` for a secret in `arguments`, which process listings and logs show.
    pub fn new(
        clear_state: bool,
        arguments: Vec<Template>,
        environment: BTreeMap<String, Template>,
    ) -> Result<Self, CrampetError> {
        if arguments.iter().any(Template::contains_secret) {
            return Err(flow_invalid("Launch arguments can't use ${secrets.…}")
                .with_hint("Pass secrets in `environment` instead"));
        }
        Ok(Self {
            clear_state,
            arguments,
            environment,
        })
    }
}
