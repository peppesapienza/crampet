//! The commands that need agents or the agents' device tools: `auth`, `author` and `device`. Their
//! arguments parse and are checked as the Swift build's, so the help and usage errors match.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;

use crampet_device::{DeviceId, DeviceLocale};
use crampet_engine::sign_in::AgentSignIn;
use crampet_engine::sign_in::{ApiKeySource, Credential, Login, VariableSource};
use crampet_engine::{
    AuthoringReply, AuthoringRequest, DeviceRequest, DeviceToolResult, DeviceWorkbench, Engine,
    KeepsDriver, KeyStoreName,
};

use crampet_primitives::{CrampetError, FlowId, Keyword, SessionId};
use crampet_projects::config::AgentRole;
use tokio::sync::oneshot;

use super::{absolute, device_options, engine, project_folder, shown_folder, spec_of};
use crate::USAGE_ERROR;
use crate::authoring_report::{AuthoringPrompter, AuthoringPrompts, follow};
use crate::device_input::{DeviceInput, listing, tool_help};
use crate::help::UsageError;
use crate::interrupt::Interrupt;
use crate::output::report_error;
use crate::parse::Parsed;
use crate::spec::{self, Spec};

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

    #[expect(clippy::too_many_lines, reason = "one arm per subcommand")]
    pub async fn execute(self) -> Result<u8, CrampetError> {
        let engine = engine()?;
        match self {
            AuthCommand::Status { check } => {
                let state = engine.agent_sign_in(None, false).await;
                println!(
                    "Agents would use  {}",
                    credential_title(&state.credential())
                );
                for (rank, (title, status)) in rows(&state).iter().enumerate() {
                    println!("  {} {title:<22} {status}", rank + 1);
                }
                println!("    config dir             {}", config_directory(&state));
                match &state.claude {
                    Ok(claude) => println!(
                        "Claude Code  {} at {}",
                        claude.version.as_deref().unwrap_or("?"),
                        claude.executable.display()
                    ),
                    Err(error) => println!("Claude Code  {}", error.message),
                }
                if check {
                    println!("\nSending a test request…");
                    engine.test_agent_sign_in().await?;
                    println!("Claude answered.");
                }
            }
            AuthCommand::Login => {
                println!("Opening Claude Code's sign-in in your browser…");
                println!(
                    "No browser? Run `{}` yourself.",
                    engine.claude_login_command()?
                );
                engine.sign_in_with_claude().await?;
                let state = engine.agent_sign_in(None, false).await;
                println!("Signed in: {}.", login_title(&state.login));
            }
            AuthCommand::Logout => {
                engine.sign_out_of_claude().await?;
                let state = engine.agent_sign_in(None, false).await;
                println!("Signed out of {}.", config_directory(&state));
            }
            AuthCommand::ConfigDir {
                directory,
                use_default,
                isolated,
            } => {
                if use_default || isolated || directory.is_some() {
                    let chosen = if isolated {
                        engine.isolated_claude_config_directory()
                    } else {
                        directory.as_deref().map(absolute)
                    };
                    engine.set_claude_config_directory(chosen.as_deref())?;
                }
                let state = engine.agent_sign_in(None, false).await;
                println!(
                    "Agents use {}: {}",
                    config_directory(&state),
                    login_title(&state.login)
                );
                if state.login == Login::SignedOut {
                    println!("hint: run `crampet auth login` to sign in there");
                }
            }
            AuthCommand::EnvList => {
                let variables = engine.agent_variables().await?;
                if variables.is_empty() {
                    println!("None. Set one with `crampet auth env set NAME=value`.");
                    return Ok(0);
                }
                let width = variables
                    .iter()
                    .map(|variable| variable.name.chars().count())
                    .max()
                    .unwrap_or_default();
                for variable in &variables {
                    println!(
                        "{:<width$}{}  · {}",
                        variable.name,
                        variable.value.as_deref().unwrap_or("(secret)"),
                        source_title(variable.source),
                        width = width + 2
                    );
                }
            }
            AuthCommand::EnvSet {
                assignments,
                secret,
            } => {
                for assignment in &assignments {
                    let (name, given) = match Self::assignment(assignment) {
                        Ok(parsed) => parsed,
                        Err(message) => return Ok(usage_failure(message)),
                    };
                    let value = match given {
                        Some(value) => value,
                        None => match secret.then(|| read_secret(&name)).flatten() {
                            Some(typed) => typed,
                            None => {
                                return Ok(usage_failure(format!(
                                    "{name} has no value: write {name}=value, or add --secret"
                                )));
                            }
                        },
                    };
                    engine.set_agent_variable(&name, &value, secret)?;
                    if secret || crampet_engine::sign_in::AgentVariable::is_always_secret(&name) {
                        println!("Set {name} (in {})", KeyStoreName::CURRENT.name);
                    } else {
                        println!("Set {name}");
                    }
                }
            }
            AuthCommand::EnvUnset { names } => {
                for name in &names {
                    engine.remove_agent_variable(name)?;
                    println!("Removed {name}");
                }
            }
        }
        Ok(0)
    }
}

/// A `ValidationError` thrown as `crampet auth env set` ran: reported as a usage error, as
/// swift-argument-parser did.
fn usage_failure(message: String) -> u8 {
    let path = [
        &spec::CRAMPET,
        spec_of("crampet auth"),
        spec_of("crampet auth env"),
        spec_of("crampet auth env set"),
    ];
    eprint!("{}", UsageError::Validation(message).report(&path));
    USAGE_ERROR
}

/// A secret's value typed without echo; `None` for an empty one or without a terminal.
#[cfg(unix)]
fn read_secret(name: &str) -> Option<String> {
    use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
    let tty = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .ok()?;
    let saved = tcgetattr(&tty).ok()?;
    let mut hidden = saved.clone();
    hidden.local_modes.remove(LocalModes::ECHO);
    tcsetattr(&tty, OptionalActions::Flush, &hidden).ok()?;
    let mut writer = &tty;
    let _ = write!(writer, "{name} (hidden): ");
    let _ = writer.flush();
    let mut line = String::new();
    let read = std::io::BufRead::read_line(&mut std::io::BufReader::new(&tty), &mut line);
    let _ = tcsetattr(&tty, OptionalActions::Flush, &saved);
    let _ = writeln!(writer);
    read.ok()?;
    let value = line.trim_end_matches(['\n', '\r']).to_owned();
    (!value.is_empty()).then_some(value)
}

/// Reading a secret unechoed isn't ported to Windows yet: give it as NAME=value there.
#[cfg(not(unix))]
fn read_secret(_name: &str) -> Option<String> {
    None
}

/// The sign-in order's three rows, as `crampet auth status` prints them.
fn rows(state: &AgentSignIn) -> [(&'static str, String); 3] {
    let signing = state
        .variables
        .iter()
        .find(|variable| Some(&variable.name) == state.signing_variable.as_ref());
    let environment = if let Some(provider) = &state.cloud_provider {
        format!("{provider} ({} variables)", state.variables.len())
    } else if let Some(variable) = &state.signing_variable {
        format!(
            "{variable} ({})",
            signing.map_or("set", |signing| source_title(signing.source))
        )
    } else if state.variables.is_empty() {
        "none".to_owned()
    } else {
        format!("{} variables, none that sign in", state.variables.len())
    };
    let saved = if state.has_stored_key {
        "saved"
    } else {
        "none"
    };
    let key = format!("{saved} in {}", KeyStoreName::CURRENT.name);
    [
        ("Environment variables", environment),
        ("API key", key),
        ("Claude account", login_title(&state.login)),
    ]
}

fn config_directory(state: &AgentSignIn) -> String {
    if state.config_directory.is_none() {
        "~/.claude (your own, the default)".to_owned()
    } else {
        state.config_directory_name()
    }
}

fn credential_title(credential: &Credential) -> String {
    match credential {
        Credential::CloudProvider(name) => name.clone(),
        Credential::ApiKey(ApiKeySource::Environment) => {
            "ANTHROPIC_API_KEY from the environment".to_owned()
        }
        Credential::ApiKey(ApiKeySource::Keychain) => {
            format!("the API key in {}", KeyStoreName::CURRENT.name)
        }
        Credential::ClaudeLogin => "the Claude account".to_owned(),
        Credential::Missing => {
            "nothing: set a variable, save a key or run `crampet auth login`".to_owned()
        }
    }
}

fn login_title(login: &Login) -> String {
    match login {
        Login::SignedIn(account) => std::iter::once("signed in".to_owned())
            .chain(account.details())
            .collect::<Vec<_>>()
            .join(" · "),
        Login::SignedOut => "signed out".to_owned(),
        Login::Unknown => "unknown (Claude Code didn't answer)".to_owned(),
    }
}

fn source_title(source: VariableSource) -> &'static str {
    match source {
        VariableSource::LoginShell => "login shell",
        VariableSource::Crampet => "set in Crampet",
        VariableSource::Process => "this command's environment",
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

    pub fn request(&self) -> AuthoringRequest {
        AuthoringRequest {
            intent: self.intent.clone(),
            environment: self.env.clone(),
            device: self.device.clone(),
            locale: self.locale.clone(),
            launch_arguments: self.launch_arguments.clone(),
            flow_id: self.flow_id.clone(),
            models: self.models(),
        }
    }

    /// Exit codes: 0 the flow was saved; 1 the session failed or ended without saving; 2 it
    /// couldn't start; 130 Ctrl-C, which cancels the session first so it stops its driver.
    pub async fn execute(self, mut interrupt: Interrupt) -> Result<u8, CrampetError> {
        let engine = engine()?;
        let project = engine.open_project(&self.project).await?;
        let handle = engine.start_authoring(&project, self.request()).await?;
        println!(
            "Authoring {} in session {}\n({})",
            handle.flow_id,
            handle.session,
            shown_folder(&handle.folder.path)
        );
        let session = handle.session;
        let stream = engine.events(&session, 1).await;
        let mut prompter = AuthoringPrompter::new(Terminal {
            engine: engine.clone(),
            session,
        });
        let following = follow(stream, &mut prompter, || engine.cancel(&session));
        let (report, failure) = tokio::select! {
            followed = following => followed,
            () = interrupt.pressed() => {
                engine.cancel(&session).await;
                return Ok(130);
            }
        };
        println!("\n{}", report.summary());
        if let Some(error) = &report.error {
            report_error(error);
        }
        if let Some(failure) = &failure {
            report_error(failure);
        }
        Ok(report.exit_code())
    }
}

/// The terminal's prompts, and replies sent to the engine.
#[derive(Debug)]
struct Terminal {
    engine: Engine,
    session: SessionId,
}

impl AuthoringPrompts for Terminal {
    async fn line(&mut self, prompt: &str) -> Option<String> {
        standard_input_line(&format!("\n{prompt}")).await
    }

    async fn reply(&mut self, reply: AuthoringReply) -> Result<(), CrampetError> {
        self.engine.reply(&self.session, reply).await
    }

    fn say(&mut self, line: &str) {
        eprintln!("{line}");
    }
}

/// The next line typed, after showing `prompt`; `None` at the end of input.
pub async fn standard_input_line(prompt: &str) -> Option<String> {
    let (sender, receiver) = oneshot::channel();
    let prompt = prompt.to_owned();
    // Reading blocks and can't be cancelled: it gets a thread of its own, which a cancel stops
    // waiting for. Not `spawn_blocking`, whose threads the runtime waits for when it shuts down.
    std::thread::spawn(move || {
        print!("{prompt}");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let read = match std::io::stdin().read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line.trim_end_matches(['\n', '\r']).to_owned()),
        };
        let _ = sender.send(read);
    });
    receiver.await.ok().flatten()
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

    pub fn request(&self) -> DeviceRequest {
        DeviceRequest {
            device: self.device.clone(),
            locale: self.locale.clone(),
            environment: self.env.clone(),
            launch_arguments: self.launch_arguments.clone(),
            keeps_driver: KeepsDriver::InBackground,
        }
    }

    /// A Ctrl-C while the device is prepared drops it, which stops what it started; at the
    /// prompt, the driver gets its shutdown request and grace period first.
    pub async fn execute(self, mut interrupt: Interrupt) -> Result<u8, CrampetError> {
        let engine = engine()?;
        let project = engine.open_project(&self.project).await?;
        println!("Preparing the device: building, booting, installing…");
        let bench = tokio::select! {
            bench = engine.open_device(&project, self.request()) => bench?,
            () = interrupt.pressed() => return Ok(130),
        };
        println!(
            "Ready on {} ({} {}), {}. Type `tools`, `help <tool>` or `quit`.",
            bench.device.name, bench.device.os_name, bench.device.os_version, bench.app_id
        );
        let code = tokio::select! {
            () = prompt(&bench) => 0,
            () = interrupt.pressed() => 130,
        };
        bench.stop().await;
        super::background::say_if_started(&engine).await;
        Ok(code)
    }
}

/// Reads tool calls at `crampet> ` until `quit` or the end of input.
async fn prompt(bench: &DeviceWorkbench) {
    while let Some(line) = standard_input_line("crampet> ").await {
        match answer(bench, &line).await {
            Ok(true) => {}
            Ok(false) => return,
            Err(error) => report_error(&error),
        }
    }
}

/// Does what `line` asks; `false` once it asks to quit.
async fn answer(bench: &DeviceWorkbench, line: &str) -> Result<bool, CrampetError> {
    match DeviceInput::new(line)? {
        DeviceInput::Empty => {}
        DeviceInput::Quit => return Ok(false),
        DeviceInput::Tools => println!("{}", listing(&bench.tools)),
        DeviceInput::Help { tool } => {
            println!("{}", tool_help(&bench.tools, tool.as_deref())?);
        }
        DeviceInput::Call { tool, arguments } => {
            let result = bench.call(&tool, &arguments).await?;
            if result.is_error {
                eprintln!("error: {}", shown(&result));
            } else {
                println!("{}", shown(&result));
            }
        }
    }
    Ok(true)
}

/// What the command prints of a result: the text, then where the picture was saved.
pub fn shown(result: &DeviceToolResult) -> String {
    match &result.image {
        Some(image) => format!("{}\nSaved to {}", result.text, image.display()),
        None => result.text.clone(),
    }
}
