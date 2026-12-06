//! The commands that need agents or the agents' device tools: `auth`, `author` and `device`. Their
//! arguments parse and are checked as the Swift build's, so the help and usage errors match; what
//! they do lands with the agents (M6), and until then they say so.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crampet_device::{DeviceId, DeviceLocale};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Keyword};
use crampet_projects::config::AgentRole;

use super::{device_options, engine, project_folder};
use crate::help::UsageError;
use crate::parse::Parsed;
use crate::spec::Spec;

/// What the agent commands answer until the agents are ported.
fn not_ported(what: &str) -> CrampetError {
    CrampetError::new(
        Code::Unsupported,
        format!("{what} isn't ported to the Rust build yet"),
    )
    .with_hint("Use the Swift crampet until crampet-agents lands (M6)")
}

/// `crampet auth`: how agents sign in (ADR-0017).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthCommand {
    Status {
        check: bool,
    },
    Login,
    Logout,
    ConfigDir {
        directory: Option<String>,
        use_default: bool,
        isolated: bool,
    },
    EnvList,
    EnvSet {
        assignments: Vec<String>,
        secret: bool,
    },
    EnvUnset {
        names: Vec<String>,
    },
}

impl AuthCommand {
    pub fn new(spec: &Spec, parsed: &Parsed) -> Result<Self, UsageError> {
        Ok(match spec.name {
            "status" => AuthCommand::Status {
                check: parsed.flag("check"),
            },
            "login" => AuthCommand::Login,
            "logout" => AuthCommand::Logout,
            "config-dir" => {
                let directory = parsed.one("directory").map(str::to_owned);
                let (use_default, isolated) = (parsed.flag("default"), parsed.flag("isolated"));
                let given = [directory.is_some(), use_default, isolated];
                if given.iter().filter(|given| **given).count() > 1 {
                    return Err(UsageError::Validation(
                        "Give a directory, --default or --isolated, not more than one.".to_owned(),
                    ));
                }
                AuthCommand::ConfigDir {
                    directory,
                    use_default,
                    isolated,
                }
            }
            "set" => AuthCommand::EnvSet {
                assignments: parsed.required_many(spec, "assignments")?,
                secret: parsed.flag("secret"),
            },
            "unset" => AuthCommand::EnvUnset {
                names: parsed.required_many(spec, "names")?,
            },
            _ => AuthCommand::EnvList,
        })
    }

    /// `NAME=value` as its name and value (`NAME=` is an empty one), `NAME` as a name alone.
    pub fn assignment(assignment: &str) -> Result<(String, Option<String>), String> {
        let (name, value) = match assignment.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (assignment, None),
        };
        if name.is_empty() {
            return Err(format!("`{assignment}` has no name: write NAME=value"));
        }
        Ok((name.to_owned(), value))
    }

    pub fn execute(self) -> Result<u8, CrampetError> {
        Err(not_ported("Agents' sign-in"))
    }
}

/// `--model sonnet` for every role, or `--model operator=haiku` for one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModelChoice {
    pub roles: Vec<AgentRole>,
    pub model: String,
}

impl ModelChoice {
    pub const ROLES: [AgentRole; 3] = [
        AgentRole::Planner,
        AgentRole::Operator,
        AgentRole::Synthesizer,
    ];

    pub fn new(argument: &str) -> Result<Self, String> {
        let Some((name, model)) = argument.split_once('=') else {
            if argument.is_empty() {
                return Err("--model needs a model".to_owned());
            }
            return Ok(Self {
                roles: Self::ROLES.to_vec(),
                model: argument.to_owned(),
            });
        };
        let Some(role) = AgentRole::from_keyword(name).filter(|role| Self::ROLES.contains(role))
        else {
            let roles: Vec<&str> = Self::ROLES.iter().map(|role| role.as_str()).collect();
            return Err(format!(
                "`{name}` isn't a role that authors: {}",
                roles.join(", ")
            ));
        };
        if model.is_empty() {
            return Err(format!("`{name}=` needs a model"));
        }
        Ok(Self {
            roles: vec![role],
            model: model.to_owned(),
        })
    }
}

/// `crampet author`: turns a journey in words into a flow, with an agent on a simulator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorCommand {
    pub intent: String,
    pub env: Option<String>,
    pub locale: Option<DeviceLocale>,
    pub device: Option<DeviceId>,
    pub launch_arguments: Vec<String>,
    pub flow_id: Option<FlowId>,
    pub model: Vec<ModelChoice>,
    pub project: PathBuf,
}

impl AuthorCommand {
    pub fn new(spec: &Spec, parsed: &Parsed) -> Result<Self, UsageError> {
        let intent = parsed.required(spec, "intent")?;
        let (locale, device) = device_options(spec, parsed)?;
        let model = parsed.transformed_many(spec, "model", ModelChoice::new)?;
        Ok(Self {
            intent,
            env: parsed.one("env").map(str::to_owned),
            locale,
            device,
            launch_arguments: parsed.many("launch-arg"),
            flow_id: parsed.one("flow-id").map(FlowId::new),
            model,
            project: project_folder(parsed),
        })
    }

    /// Each role's model, a later `--model` winning.
    pub fn models(&self) -> BTreeMap<AgentRole, String> {
        self.model
            .iter()
            .flat_map(|choice| {
                choice
                    .roles
                    .iter()
                    .map(|role| (*role, choice.model.clone()))
            })
            .collect()
    }

    pub async fn execute(self) -> Result<u8, CrampetError> {
        let engine = engine()?;
        engine.open_project(&self.project).await?;
        Err(not_ported("Authoring"))
    }
}

/// `crampet device`: the device tools an agent drives an app with, called by hand at a prompt.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceCommand {
    pub env: Option<String>,
    pub locale: Option<DeviceLocale>,
    pub device: Option<DeviceId>,
    pub launch_arguments: Vec<String>,
    pub project: PathBuf,
}

impl DeviceCommand {
    pub fn new(spec: &Spec, parsed: &Parsed) -> Result<Self, UsageError> {
        let (locale, device) = device_options(spec, parsed)?;
        Ok(Self {
            env: parsed.one("env").map(str::to_owned),
            locale,
            device,
            launch_arguments: parsed.many("launch-arg"),
            project: project_folder(parsed),
        })
    }

    pub async fn execute(self) -> Result<u8, CrampetError> {
        let engine = engine()?;
        engine.open_project(&self.project).await?;
        Err(not_ported("`crampet device` (the agents' device tools)"))
    }
}
