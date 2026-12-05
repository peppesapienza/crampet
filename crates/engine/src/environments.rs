//! `Engine+Environments.swift`: a project's environments (D39–D41), the names of the variables
//! and secrets each one gives, and its gitignored `.crampet/env/<name>.env`. These use cases
//! return names, never values: values are read only by the runner and `fill_secret` (boundary 7).

use std::path::Path;

use crampet_persistence::ProjectFolder;
use crampet_primitives::CrampetError;
use crampet_projects::Project;
use crampet_secrets::{EnvironmentFile, ProjectSecrets, ProjectVariables};

use crate::Engine;

/// A variable or secret a run can use: its name and where its value is, never the value.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ValueSummary {
    pub name: String,
    pub kind: value_summary::Kind,
    /// Every place that has a value, in lookup order: a run uses the first. Empty when the
    /// environment declares it and nothing sets it.
    pub sources: Vec<value_summary::Source>,
}

pub mod value_summary {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum Kind {
        /// `${vars.NAME}`, logged.
        Variable,
        /// `${secrets.NAME}`, never logged.
        Secret,
    }

    /// Where a value can be (D39, D40).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum Source {
        /// The process environment: `NAME` for a variable, `SECRET_NAME` for a secret.
        Environment,
        /// The environment's `.crampet/env/<name>.env`.
        File,
    }

    impl From<crampet_secrets::Source> for Source {
        fn from(source: crampet_secrets::Source) -> Self {
            match source {
                crampet_secrets::Source::Environment => Source::Environment,
                crampet_secrets::Source::File => Source::File,
            }
        }
    }
}

impl Engine {
    /// Adds the entries of the dotenv file at `file` to the environment's
    /// `.crampet/env/<name>.env`, replacing those with the same names; the file is written
    /// owner-only and gitignored. Returns the names imported, as the file writes them (`SECRET_`
    /// for a secret). Fails with `INVALID_ARGS` when the project's folder no longer holds
    /// `.crampet`, `environment` isn't declared or there's no `file`; `CONFIG_INVALID` when a file
    /// isn't dotenv or `file` holds a name the environment doesn't declare.
    pub fn import_environment(
        &self,
        file: &Path,
        environment: &str,
        project: &Project,
    ) -> Result<Vec<String>, CrampetError> {
        Self::environment_file(environment, project)?.import_values(file)
    }

    /// The variables and secrets a run in `environment` can use, by name, and where each one's
    /// value comes from. Without an environment, only the `SECRET_<NAME>` env vars. Fails as
    /// `import_environment`, apart from the file to import.
    pub fn values(
        &self,
        environment: Option<&str>,
        project: &Project,
    ) -> Result<Vec<ValueSummary>, CrampetError> {
        ProjectFolder::new(&project.root).check_exists()?;
        let file = environment
            .map(|name| Self::environment_file(name, project))
            .transpose()?;
        let summary = |kind| {
            move |(name, sources): (String, Vec<crampet_secrets::Source>)| ValueSummary {
                name,
                kind,
                sources: sources.into_iter().map(Into::into).collect(),
            }
        };
        let mut values: Vec<ValueSummary> =
            ProjectSecrets::reading(file.clone(), self.environment())
                .sources()?
                .into_iter()
                .map(summary(value_summary::Kind::Secret))
                .collect();
        if let Some(file) = file {
            values.extend(
                ProjectVariables::new(file, self.environment())
                    .sources()?
                    .into_iter()
                    .map(summary(value_summary::Kind::Variable)),
            );
        }
        values.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(values)
    }

    /// The file of `environment`, which the project's `crampet.yaml` must declare.
    pub(crate) fn environment_file(
        environment: &str,
        project: &Project,
    ) -> Result<EnvironmentFile, CrampetError> {
        let folder = ProjectFolder::new(&project.root);
        folder.check_exists()?;
        Ok(EnvironmentFile::new(
            &folder.directory(),
            environment,
            project.config.environment(environment)?.clone(),
        ))
    }
}
