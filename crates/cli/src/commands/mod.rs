//! Each command's arguments, converted and checked as the Swift build's `ParsableCommand`s did,
//! and what it does: it calls `Engine` and prints, with no business logic of its own (boundary 1).

pub mod agents;
pub mod background;
pub mod heal;
pub mod proposals;
pub mod run;
pub mod services;
pub mod setup;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crampet_device::{DeviceId, DeviceLocale};
use crampet_engine::{Engine, EngineConfiguration};

use crampet_execution::HealMode;
use crampet_primitives::{CrampetError, Keyword, Platform};
use crampet_projects::VariableName;

use crate::help::{UsageError, command_name};
use crate::interrupt::Interrupt;
use crate::parse::Parsed;
use crate::spec::{self, Spec};

pub use agents::{AuthCommand, AuthorCommand, DeviceCommand, ModelChoice};
pub use background::BackgroundCommand;
pub use heal::HealCommand;
pub use proposals::ProposalsCommand;
pub use run::RunCommand;
pub use services::ServicesCommand;
pub use setup::{BuildCommand, EnvImportCommand, EnvListCommand, InitCommand};

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Doctor { clean: bool },
    Init(InitCommand),
    Inspect { folder: PathBuf },
    Build(BuildCommand),
    Run(RunCommand),
    Heal(HealCommand),
    Proposals(ProposalsCommand),
    EnvImport(EnvImportCommand),
    EnvList(EnvListCommand),
    Services(ServicesCommand),
    Background(BackgroundCommand),
    Auth(AuthCommand),
    Device(DeviceCommand),
    Author(AuthorCommand),
}

impl Command {
    /// The command `path` names, with `parsed` converted: transforms and required arguments in
    /// declaration order, then the command's own checks.
    pub fn new(path: &[&'static Spec], parsed: &Parsed) -> Result<Self, UsageError> {
        let Some(spec) = path.last().copied() else {
            return Err(UsageError::Validation("No command".to_owned()));
        };
        Ok(match command_name(path).as_str() {
            "crampet doctor" => Command::Doctor {
                clean: parsed.flag("clean"),
            },
            "crampet init" => Command::Init(InitCommand::new(spec, parsed)),
            "crampet inspect" => Command::Inspect {
                folder: folder(parsed.one("path").unwrap_or(".")),
            },
            "crampet build" => Command::Build(BuildCommand::new(spec, parsed)?),
            "crampet run" => Command::Run(RunCommand::new(spec, parsed)?),
            "crampet heal" => Command::Heal(HealCommand::new(spec, parsed)?),
            name if name.starts_with("crampet proposals") => {
                Command::Proposals(ProposalsCommand::new(spec, parsed)?)
            }
            "crampet env import" => Command::EnvImport(EnvImportCommand::new(spec, parsed)?),
            "crampet env list" => Command::EnvList(EnvListCommand::new(parsed)),
            "crampet device" => Command::Device(DeviceCommand::new(spec, parsed)?),
            "crampet author" => Command::Author(AuthorCommand::new(spec, parsed)?),
            name if name.starts_with("crampet services") => {
                Command::Services(ServicesCommand::new(spec, parsed)?)
            }
            name if name.starts_with("crampet background") => {
                Command::Background(BackgroundCommand::new(spec))
            }
            name if name.starts_with("crampet auth") => {
                Command::Auth(AuthCommand::new(spec, parsed)?)
            }
            name => return Err(UsageError::Validation(format!("No command `{name}`"))),
        })
    }

    /// Runs the command; `Ok` is its exit code, an error exits 2 after `error:` and `hint:`.
    pub async fn execute(self, interrupt: Interrupt) -> Result<u8, CrampetError> {
        match self {
            Command::Doctor { clean } => setup::doctor(clean).await,
            Command::Init(command) => command.execute().await,
            Command::Inspect { folder } => setup::inspect(&folder).await,
            Command::Build(command) => command.execute().await,
            Command::Run(command) => command.execute(interrupt).await,
            Command::Heal(command) => command.execute(interrupt).await,
            Command::Proposals(command) => command.execute().await,
            Command::EnvImport(command) => command.execute().await,
            Command::EnvList(command) => command.execute().await,
            Command::Services(command) => command.execute().await,
            Command::Background(command) => command.execute(interrupt).await,
            Command::Auth(command) => command.execute().await,
            Command::Device(command) => command.execute(interrupt).await,
            Command::Author(command) => command.execute(interrupt).await,
        }
    }

    /// Whether the command stops on its own at a Ctrl-C, reporting what it did: the others are
    /// dropped, which stops their children, and exit 130.
    pub fn handles_interrupts(&self) -> bool {
        matches!(
            self,
            Command::Run(_)
                | Command::Heal(_)
                | Command::Author(_)
                | Command::Device(_)
                | Command::Background(BackgroundCommand::Serve)
        )
    }
}

/// An engine on this machine's store (`CRAMPET_STORE`, else the OS's) and real adapters.
pub fn engine() -> Result<Engine, CrampetError> {
    let configuration = EngineConfiguration::from_process()?;
    // Without its path a command only starts its own driver.
    let crampet = std::env::current_exe().ok();
    Ok(Engine::new(configuration.with_background(crampet)))
}

/// A command-line path, absolute against the current directory as it is when parsed, with `.`
/// components left out as Foundation's file URLs do.
pub fn absolute(path: &str) -> PathBuf {
    let path = Path::new(path);
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    joined.components().collect()
}

/// `absolute`, for a folder: ending in a separator, as the Swift build's directory URLs did, so
/// messages that name it (`No Crampet project at …/`) read the same.
pub fn folder(path: &str) -> PathBuf {
    PathBuf::from(shown_folder(&absolute(path)))
}

/// A folder as the Swift build prints a directory URL's path: with a trailing separator.
pub fn shown_folder(folder: &Path) -> String {
    let mut shown = folder.display().to_string();
    if !shown.ends_with(std::path::MAIN_SEPARATOR) {
        shown.push(std::path::MAIN_SEPARATOR);
    }
    shown
}

/// `--project`: a folder in the project.
fn project_folder(parsed: &Parsed) -> PathBuf {
    folder(parsed.one("project").unwrap_or("."))
}

/// `--var NAME=value`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableAssignment {
    pub name: String,
    pub value: String,
}

impl VariableAssignment {
    pub fn new(argument: &str) -> Result<Self, String> {
        let Some((name, value)) = argument.split_once('=') else {
            return Err(format!("`{argument}` isn't NAME=value"));
        };
        if !name.is_variable_name() {
            return Err(format!(
                "`{name}` isn't a variable name: letters, digits and _, not starting with a digit"
            ));
        }
        Ok(Self {
            name: name.to_owned(),
            value: value.to_owned(),
        })
    }
}

/// The `--var`s by name: a later one wins.
fn variable_values(assignments: &[VariableAssignment]) -> BTreeMap<String, String> {
    assignments
        .iter()
        .map(|assignment| (assignment.name.clone(), assignment.value.clone()))
        .collect()
}

/// `--locale`.
pub fn locale(argument: &str) -> Result<DeviceLocale, String> {
    DeviceLocale::new(argument).ok_or_else(|| {
        format!("`{argument}` isn't a locale: a language code, then a region, such as de_DE")
    })
}

/// `--heal`.
pub fn heal_mode(word: &str) -> Option<HealMode> {
    match word {
        "off" => Some(HealMode::Off),
        "propose" => Some(HealMode::Propose),
        "auto" => Some(HealMode::Auto),
        _ => None,
    }
}

pub fn platform(word: &str) -> Option<Platform> {
    Platform::from_keyword(word)
}

/// The run's and the device's `--locale`, `--device-id` and `--env`, shared by `run`, `device`
/// and `author`.
fn device_options(
    spec: &Spec,
    parsed: &Parsed,
) -> Result<(Option<DeviceLocale>, Option<DeviceId>), UsageError> {
    let locale = parsed.transformed(spec, "locale", locale)?;
    Ok((locale, parsed.one("device-id").map(DeviceId::new)))
}

/// Every command's spec, for tests that parse one command's arguments as `Command.parse` did.
pub fn spec_of(name: &str) -> &'static Spec {
    let mut path = vec![&spec::CRAMPET];
    for word in name.split_whitespace().skip(1) {
        let Some(next) = path.last().and_then(|spec| spec.subcommand(word)) else {
            break;
        };
        path.push(next);
    }
    path.last().copied().unwrap_or(&spec::CRAMPET)
}
