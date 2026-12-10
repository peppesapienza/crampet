//! The Secrets adapter: the values a run reads from outside the repo (D39, D40).
//! `EnvironmentFile` is an environment's gitignored `.crampet/env/<name>.env`; `ProjectSecrets`
//! implements crampet-projects' `SecretProvider` and `ProjectVariables` resolves `${vars.NAME}`.
//! No type prints a secret's value (boundary 7). See docs/02-architecture.md.
//!
//! Ported from `packages/core/Sources/Secrets` (#296).

mod contents;
mod env_names;
mod env_secret_provider;
mod environment_file;
mod project_secrets;
mod project_variables;

pub use env_secret_provider::{EnvSecretProvider, process_environment};
pub use environment_file::{EnvironmentFile, Names, SECRET_PREFIX};
pub use project_secrets::{ProjectSecrets, Source};
pub use project_variables::ProjectVariables;
