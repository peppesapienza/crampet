use std::collections::BTreeMap;
use std::fmt;

use async_trait::async_trait;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Secret};
use crampet_projects::{SecretProvider, VariableName};

use crate::env_names::EnvNames;
use crate::environment_file::SECRET_PREFIX;

/// Secrets from the process environment: `SECRET_<NAME>` holds `${secrets.NAME}`, as a pipeline
/// passes them or a local run overrides the environment's file (D39, D40). The prefix is the
/// allow-list: no other env var is read as a secret. An empty variable counts as unset, since CI
/// systems expand a secret they don't have to "".
///
/// Names, the prefix included, match as the OS matches env vars (D78): on Windows `secret_pin`
/// is `SECRET_PIN`.
#[derive(Clone, Default)]
pub struct EnvSecretProvider {
    /// The values by secret name: only the environment's `SECRET_*` variables, so nothing else
    /// from the environment is kept.
    values: BTreeMap<String, Secret<String>>,
    pub(crate) env_names: EnvNames,
}

impl EnvSecretProvider {
    pub const PREFIX: &str = SECRET_PREFIX;

    /// The secrets among `environment`'s variables (`process_environment()` for this process's).
    pub fn new<K: AsRef<str>, V: AsRef<str>>(
        environment: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        Self::matching(EnvNames::HOST, environment)
    }

    pub(crate) fn matching<K: AsRef<str>, V: AsRef<str>>(
        env_names: EnvNames,
        environment: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        let values = environment
            .into_iter()
            .filter(|(_, value)| !value.as_ref().is_empty())
            .filter_map(|(key, value)| {
                let name = env_names.strip_prefix(key.as_ref(), SECRET_PREFIX)?;
                // `SECRET_` alone, or `SECRET_1PIN`, is no `${secrets.NAME}`.
                name.is_variable_name()
                    .then(|| (name.to_owned(), Secret::new(value.as_ref().to_owned())))
            })
            .collect();
        Self { values, env_names }
    }

    /// This process's secrets.
    pub fn from_process() -> Self {
        Self::new(process_environment())
    }

    /// The secrets' names, sorted.
    pub fn names(&self) -> Vec<String> {
        self.values.keys().cloned().collect()
    }

    /// The env var that holds the secret `name`.
    pub fn variable(name: &str) -> String {
        format!("{SECRET_PREFIX}{name}")
    }

    pub(crate) fn value(&self, name: &str) -> Option<&str> {
        self.env_names
            .get(&self.values, name)
            .map(|value| value.expose().as_str())
    }
}

#[async_trait]
impl SecretProvider for EnvSecretProvider {
    async fn secret(&self, name: &str) -> Result<String, CrampetError> {
        self.value(name).map(str::to_owned).ok_or_else(|| {
            CrampetError::new(
                Code::SecretNotFound,
                format!("No secret {name} in the environment"),
            )
            .with_hint(format!("Set {}", Self::variable(name)))
        })
    }
}

/// Names only, so logs and test failures can't leak a value.
impl fmt::Display for EnvSecretProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EnvSecretProvider(names: {:?})", self.names())
    }
}

impl fmt::Debug for EnvSecretProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// This process's environment, as Swift's `ProcessInfo.environment`: the variables whose name and
/// value are UTF-8 (others can't name a `${vars.NAME}` or hold a secret Crampet types).
pub fn process_environment() -> BTreeMap<String, String> {
    std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}
