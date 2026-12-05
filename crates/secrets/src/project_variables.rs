use std::collections::BTreeMap;

use crampet_primitives::CrampetError;

use crate::{EnvironmentFile, Source};

/// An environment's `${vars.NAME}` values as Engine resolves them (D40): the env var `NAME`
/// first, then the environment's `.crampet/env/<name>.env`; `--var` overrides both. Only names the
/// environment declares under `vars:` are read, so a flow can't read any other env var (a CI token
/// would end up in logs: variables aren't redacted). Names match case-sensitively on every OS, as
/// in Swift.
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
        let environment = environment
            .into_iter()
            .filter(|(key, value)| {
                file.declaration
                    .vars
                    .iter()
                    .any(|name| name == key.as_ref())
                    && !value.as_ref().is_empty()
            })
            .map(|(key, value)| (key.as_ref().to_owned(), value.as_ref().to_owned()))
            .collect();
        Self { file, environment }
    }

    /// The value of every declared variable that has one. Fails with `CONFIG_INVALID` when the
    /// file isn't dotenv or holds an undeclared name.
    pub fn values(&self) -> Result<BTreeMap<String, String>, CrampetError> {
        let mut values = self.file.variables()?;
        values.extend(self.environment.clone());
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
