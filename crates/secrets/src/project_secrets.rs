use std::collections::BTreeMap;
use std::fmt;

use async_trait::async_trait;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Secret};
use crampet_projects::SecretProvider;
use tracing::debug;

use crate::{EnvSecretProvider, EnvironmentFile};

/// Where a secret's or a variable's value can be, in lookup order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// `SECRET_<NAME>` (a secret) or `NAME` (a variable) in the process environment.
    Environment,
    /// The environment's `.crampet/env/<name>.env`.
    File,
}

impl Source {
    pub const ALL: [Source; 2] = [Source::Environment, Source::File];

    /// What a log says: the env var, or the environment's file.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Environment => "env var",
            Self::File => "env file",
        }
    }
}

/// A run's secrets as Engine resolves them (D39, D40): `SECRET_<NAME>` from the process
/// environment first (a pipeline, or a one-off override), then the selected environment's
/// `.crampet/env/<name>.env`. A run without an environment has only the env vars.
#[derive(Clone)]
pub struct ProjectSecrets {
    pub environment: EnvSecretProvider,
    /// `None` for a run without an environment.
    pub file: Option<EnvironmentFile>,
}

impl ProjectSecrets {
    pub fn new(environment: EnvSecretProvider, file: Option<EnvironmentFile>) -> Self {
        Self { environment, file }
    }

    /// `file` with the secrets among `environment`'s variables (`process_environment()` for this
    /// process's).
    pub fn reading<K: AsRef<str>, V: AsRef<str>>(
        file: Option<EnvironmentFile>,
        environment: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        Self::new(EnvSecretProvider::new(environment), file)
    }

    /// Every secret's name, and the sources with a value for it in lookup order: a run uses the
    /// first. A secret the environment declares and nothing sets has none. Names only, never
    /// values.
    pub fn sources(&self) -> Result<BTreeMap<String, Vec<Source>>, CrampetError> {
        let mut sources: BTreeMap<String, Vec<Source>> = self
            .file
            .iter()
            .flat_map(|file| file.declaration.secrets.iter())
            .map(|name| (name.clone(), Vec::new()))
            .collect();
        for source in Source::ALL {
            for name in self.names(source)? {
                // An env var may spell a declared secret's name in another case (Windows): it's
                // that secret, not a second one.
                let declared: Vec<String> = sources
                    .keys()
                    .filter(|known| {
                        source == Source::Environment
                            && self.environment.env_names.same(known, &name)
                    })
                    .cloned()
                    .collect();
                if declared.is_empty() {
                    sources.entry(name).or_default().push(source);
                }
                for known in declared {
                    sources.entry(known).or_default().push(source);
                }
            }
        }
        Ok(sources)
    }

    /// The value of every secret it has, by name: what a session's log redacts (D43), whichever
    /// step types one. Fails with `CONFIG_INVALID` when the environment's file isn't dotenv.
    pub fn values(&self) -> Result<BTreeMap<String, Secret<String>>, CrampetError> {
        let mut values = BTreeMap::new();
        for name in self.sources()?.into_keys() {
            for source in Source::ALL {
                if let Some(found) = self.value(&name, source)? {
                    debug!(secret = %name, source = source.as_str(), "secret resolved");
                    values.insert(name, Secret::new(found));
                    break;
                }
            }
        }
        Ok(values)
    }

    fn value(&self, name: &str, source: Source) -> Result<Option<String>, CrampetError> {
        match source {
            Source::Environment => Ok(self.environment.value(name).map(str::to_owned)),
            Source::File => match &self.file {
                Some(file) => file.secret(name),
                None => Ok(None),
            },
        }
    }

    fn names(&self, source: Source) -> Result<Vec<String>, CrampetError> {
        match source {
            Source::Environment => Ok(self.environment.names()),
            Source::File => match &self.file {
                Some(file) => Ok(file.names()?.secrets),
                None => Ok(Vec::new()),
            },
        }
    }
}

#[async_trait]
impl SecretProvider for ProjectSecrets {
    async fn secret(&self, name: &str) -> Result<String, CrampetError> {
        for source in Source::ALL {
            if let Some(value) = self.value(name, source)? {
                debug!(secret = %name, source = source.as_str(), "secret resolved");
                return Ok(value);
            }
        }
        debug!(secret = %name, code = %Code::SecretNotFound, "secret not found");
        let variable = EnvSecretProvider::variable(name);
        let hint = match &self.file {
            Some(file) => format!(
                "Set {variable}, or add {variable}=… to {}",
                file.path.display()
            ),
            None => {
                format!("Set {variable}, or select an environment whose file has it with --env")
            }
        };
        Err(CrampetError::new(Code::SecretNotFound, format!("No secret {name}")).with_hint(hint))
    }
}

/// Names and places only, so logs and test failures can't leak a value.
impl fmt::Display for ProjectSecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "ProjectSecrets(environment: {}, file: ",
            self.environment
        )?;
        match &self.file {
            Some(file) => write!(f, "{file})"),
            None => f.write_str("none)"),
        }
    }
}

impl fmt::Debug for ProjectSecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
