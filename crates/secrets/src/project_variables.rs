use std::collections::BTreeMap;

use crampet_primitives::CrampetError;
use tracing::debug;

use crate::env_names::EnvNames;
use crate::{EnvironmentFile, Source};

/// An environment's `${vars.NAME}` values as Engine resolves them (D40): the env var `NAME`
/// first, then the environment's `.crampet/env/<name>.env`; `--var` overrides both. Only names the
/// environment declares under `vars:` are read, so a flow can't read any other env var (a CI token
/// would end up in logs: variables aren't redacted). An env var's name matches as the OS matches it
/// (D78): ignoring case on Windows.
#[derive(Clone, Debug)]
pub struct ProjectVariables {
    pub file: EnvironmentFile,
    /// The declared variables the process environment sets; an empty one is unset.
    environment: BTreeMap<String, String>,
}

impl ProjectVariables {
    /// `file` with the declared variables among `environment`'s (`process_environment()` for this
    /// process's).
    pub fn new<K: AsRef<str>, V: AsRef<str>>(
        file: EnvironmentFile,
        environment: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        Self::matching(EnvNames::HOST, file, environment)
    }

    pub(crate) fn matching<K: AsRef<str>, V: AsRef<str>>(
        env_names: EnvNames,
        file: EnvironmentFile,
        environment: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        let set: BTreeMap<String, String> = environment
            .into_iter()
            .filter(|(_, value)| !value.as_ref().is_empty())
            .map(|(key, value)| (key.as_ref().to_owned(), value.as_ref().to_owned()))
            .collect();
        // Under the declared name, which is what the file and a flow call it.
        let environment = file
            .declaration
            .vars
            .iter()
            .filter_map(|name| Some((name.clone(), env_names.get(&set, name)?.clone())))
            .collect();
        Self { file, environment }
    }

    /// The value of every declared variable that has one. Fails with `CONFIG_INVALID` when the
    /// file isn't dotenv or holds an undeclared name.
    pub fn values(&self) -> Result<BTreeMap<String, String>, CrampetError> {
        let mut values = self.file.variables()?;
        values.extend(self.environment.clone());
        for name in &self.file.declaration.vars {
            let source = if self.environment.contains_key(name) {
                Some(Source::Environment)
            } else if values.contains_key(name) {
                Some(Source::File)
            } else {
                None
            };
            debug!(variable = %name, source = source.map(Source::as_str), "variable resolved");
        }
        Ok(values)
    }

    /// Every declared variable's name, and the sources with a value for it in lookup order: a
    /// run uses the first. None when nothing sets it.
    pub fn sources(&self) -> Result<BTreeMap<String, Vec<Source>>, CrampetError> {
        let in_file = self.file.names()?.variables;
        Ok(self
            .file
            .declaration
            .vars
            .iter()
            .map(|name| {
                let sources = Source::ALL
                    .into_iter()
                    .filter(|source| match source {
                        Source::Environment => self.environment.contains_key(name),
                        Source::File => in_file.contains(name),
                    })
                    .collect();
                (name.clone(), sources)
            })
            .collect())
    }
}
