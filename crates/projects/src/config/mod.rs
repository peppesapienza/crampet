//! A project's `.crampet/crampet.yaml` and its sections. Swift's `ProjectConfig.IOSTarget` and
//! friends are this module's types (`config::IosTarget`).

mod reading;
mod writing;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::Duration;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword, Platform, ProjectId, SystemService};

use crate::AppTarget;
use crate::keywords;

#[track_caller]
fn invalid(message: impl Into<String>) -> CrampetError {
    CrampetError::new(Code::ConfigInvalid, message)
}

/// A project's `.crampet/crampet.yaml` (docs/03-domain-model.md, Projects): what to build and
/// run, on which device, and the policies of runs, heals and agents. Every section defaults to
/// the owner's decisions, so a config only says what differs. Sections other contexts consume are
/// plain settings here; `Engine` maps them to those contexts' types.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectConfig {
    /// `project.id`: the UUID `crampet init` writes, so the project keeps its identity on every
    /// clone, machine and CI runner (D36). Required.
    pub id: ProjectId,
    pub targets: Targets,
    pub device: Device,
    /// By name (`staging`); `crampet run --env` picks one.
    pub environments: BTreeMap<String, Environment>,
    pub defaults: Defaults,
    /// The project's own OS noise: prompts the runner answers while a step waits (D15).
    pub interruptions: Vec<Interruption>,
    pub evidence: Evidence,
    pub healing: Healing,
    agents: Agents,
    /// Agents may not tap elements with these labels until the user confirms
    /// (docs/06-agents.md).
    pub dangerous_labels: Vec<String>,
}

impl ProjectConfig {
    /// The `crampet:` version this Crampet reads; like the flow format's, unstable while 0 (D17).
    pub const FORMAT_VERSION: i64 = 0;

    /// A config with `targets` and every other section at its default. Fails with
    /// `CONFIG_INVALID` when `targets` names no platform.
    pub fn new(id: ProjectId, targets: Targets) -> Result<Self, CrampetError> {
        if targets.platforms().is_empty() {
            return Err(invalid("`targets` names no platform").with_hint(
                "Add the app's iOS target: `ios: { project: …, scheme: …, bundleId: … }`",
            ));
        }
        Ok(Self {
            id,
            targets,
            device: Device::default(),
            environments: BTreeMap::new(),
            defaults: Defaults::default(),
            interruptions: Vec::new(),
            evidence: Evidence::default(),
            healing: Healing::default(),
            agents: Agents::default(),
            dangerous_labels: Vec::new(),
        })
    }

    pub fn agents(&self) -> &Agents {
        &self.agents
    }

    /// This config with its iOS device's services changed. `CONFIG_INVALID` when it pins no
    /// device: an unpinned simulator isn't Crampet's to change.
    pub fn with_services(&self, change: &ServicesChange) -> Result<ProjectConfig, CrampetError> {
        let mut config = self.clone();
        let Some(ios) = &mut config.device.ios else {
            return Err(invalid("crampet.yaml names no iOS simulator to run on")
                .with_hint("Set device.ios.model, such as iPhone 17"));
        };
        ios.services = change.applied(std::mem::take(&mut ios.services));
        Ok(config)
    }

    /// This config with `agents` in place of its own.
    #[must_use]
    pub fn replacing(&self, agents: Agents) -> ProjectConfig {
        Self {
            agents,
            ..self.clone()
        }
    }

    /// The environment `crampet run --env <name>` selects (D41); a run without `--env` has none.
    /// Fails with `INVALID_ARGS` when `crampet.yaml` doesn't declare `name`, listing those it does.
    pub fn environment(&self, name: &str) -> Result<&Environment, CrampetError> {
        self.environments.get(name).ok_or_else(|| {
            let declared: Vec<&str> = self.environments.keys().map(String::as_str).collect();
            let hint = if declared.is_empty() {
                format!("Declare it under `environments:`, e.g. `{name}: {{ secrets: [] }}`")
            } else {
                format!("Use one of: {}", declared.join(", "))
            };
            CrampetError::new(
                Code::InvalidArguments,
                format!("No environment `{name}` in crampet.yaml"),
            )
            .with_hint(hint)
        })
    }
}

// Targets

/// The app to build and run, per platform. v1 runs iOS only (ADR-0008).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Targets {
    pub ios: Option<IosTarget>,
}

impl Targets {
    /// The platforms with a target: those a flow applies to unless it says otherwise.
    pub fn platforms(&self) -> Vec<Platform> {
        if self.ios.is_some() {
            vec![Platform::Ios]
        } else {
            vec![]
        }
    }

    /// What `BuildStrategy` builds for `platform`. Fails with `UNSUPPORTED` when the config has
    /// no target for it.
    pub fn target(&self, platform: Platform) -> Result<AppTarget, CrampetError> {
        if let (Some(ios), Platform::Ios) = (&self.ios, platform) {
            return Ok(AppTarget::Ios(ios.clone()));
        }
        let platforms: Vec<&str> = self.platforms().into_iter().map(Keyword::as_str).collect();
        Err(CrampetError::new(
            Code::Unsupported,
            format!("crampet.yaml has no {} target", platform.as_str()),
        )
        .with_hint(format!("Its targets are for {}", platforms.join(", "))))
    }
}

/// What holds an iOS target's scheme. Paths are relative to the repository root (the folder that
/// holds `.crampet/`), with `/` on every OS: they're written to `crampet.yaml`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Container {
    Project(String),
    Workspace(String),
}

impl Container {
    pub fn path(&self) -> &str {
        match self {
            Container::Project(path) | Container::Workspace(path) => path,
        }
    }
}

/// An iOS app target: how `xcodebuild` builds it and the bundle id it installs as.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IosTarget {
    pub container: Container,
    pub scheme: String,
    pub configuration: String,
    pub bundle_id: String,
}

impl IosTarget {
    pub const DEFAULT_CONFIGURATION: &str = "Debug";

    /// A target built in the default configuration.
    pub fn new(
        container: Container,
        scheme: impl Into<String>,
        bundle_id: impl Into<String>,
    ) -> Self {
        Self {
            container,
            scheme: scheme.into(),
            configuration: Self::DEFAULT_CONFIGURATION.to_owned(),
            bundle_id: bundle_id.into(),
        }
    }

    #[must_use]
    pub fn with_configuration(mut self, configuration: impl Into<String>) -> Self {
        self.configuration = configuration.into();
        self
    }
}

// Device

/// The device runs and authoring sessions use: pinned, so screen text and layout don't depend on
/// the host (docs/02-architecture.md §6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// The device's language and region, as a locale identifier (`de_DE`); for every platform.
    pub locale: String,
    pub ios: Option<IosDevice>,
}

impl Device {
    /// `en_US` unless a project says otherwise (D29).
    pub const DEFAULT_LOCALE: &str = "en_US";
}

impl Default for Device {
    fn default() -> Self {
        Self {
            locale: Self::DEFAULT_LOCALE.to_owned(),
            ios: None,
        }
    }
}

/// The model runs need and, optionally, its OS: a simulator to find, or to create (#199).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IosDevice {
    /// The model's name, as `simctl` lists it: `iPhone 17`.
    pub model: String,
    /// The OS version, `27` (any 27.x) or `27.0`; the newest installed one when `None`.
    pub os: Option<String>,
    pub services: Services,
}

/// The system services the project's simulator goes without (D84).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Services {
    /// Every one but these, those a later Crampet adds included: the fast mode.
    Fast { keep: BTreeSet<SystemService> },
    /// Only these are off.
    Without(BTreeSet<SystemService>),
}

impl Default for Services {
    /// Every one is on, as Xcode makes a simulator.
    fn default() -> Self {
        Self::Without(BTreeSet::new())
    }
}

impl Services {
    pub fn fast() -> Self {
        Self::Fast {
            keep: BTreeSet::new(),
        }
    }

    pub fn is_fast(&self) -> bool {
        matches!(self, Self::Fast { .. })
    }

    pub fn is_on(&self, service: SystemService) -> bool {
        match self {
            Self::Fast { keep } => keep.contains(&service),
            Self::Without(off) => !off.contains(&service),
        }
    }

    pub fn off(&self) -> BTreeSet<SystemService> {
        let services = SystemService::ALL.iter().copied();
        services.filter(|service| !self.is_on(*service)).collect()
    }

    /// These with `service` on or off, the fast mode staying what it is.
    #[must_use]
    pub fn setting(mut self, service: SystemService, on: bool) -> Self {
        let (listed, is_listed) = match &mut self {
            Self::Fast { keep } => (keep, on),
            Self::Without(off) => (off, !on),
        };
        if is_listed {
            listed.insert(service);
        } else {
            listed.remove(&service);
        }
        self
    }
}

/// A change to a project's services, made to those in its file rather than to a copy read before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServicesChange {
    /// These on, or off.
    Set(Vec<SystemService>, bool),
    /// In or out of the fast mode, from which nothing changes when it's so already.
    FastMode(bool),
    Replace(Services),
}

impl ServicesChange {
    #[must_use]
    pub fn applied(&self, services: Services) -> Services {
        match self {
            Self::Set(named, on) => named.iter().fold(services, |services, service| {
                services.setting(*service, *on)
            }),
            Self::FastMode(is_fast) if *is_fast == services.is_fast() => services,
            Self::FastMode(true) => Services::fast(),
            Self::FastMode(false) => Services::default(),
            Self::Replace(new) => new.clone(),
        }
    }
}

// Environments, defaults, interruptions, evidence

/// What an environment's flows may read (D35, D40): the names, never the values. The values are
/// in the environment's gitignored `.crampet/env/<name>.env`, or in env vars the pipeline sets:
/// `NAME` for a variable, `SECRET_NAME` for a secret.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Environment {
    /// The `${vars.NAME}` it gives values to: only these are read from env vars and the file (an
    /// allow-list, so a flow can't read any of the process's env vars).
    pub vars: Vec<String>,
    /// The `${secrets.NAME}` its flows need: checked before a run, and the only names agents see
    /// (docs/02-architecture.md §6).
    pub secrets: Vec<String>,
}

impl Environment {
    /// Fails with `CONFIG_INVALID` for a name that isn't `[A-Za-z_][A-Za-z0-9_]*`, or one listed
    /// twice or as both a variable and a secret.
    pub fn new(vars: Vec<String>, secrets: Vec<String>) -> Result<Self, CrampetError> {
        let names: Vec<&String> = vars.iter().chain(&secrets).collect();
        if let Some(name) = names.iter().find(|name| !name.is_variable_name()) {
            return Err(invalid(format!("`{name}` isn't a variable name"))
                .with_hint("A name is letters, digits and _, and doesn't start with a digit"));
        }
        let mut seen = HashSet::new();
        if let Some(name) = names.iter().find(|name| !seen.insert(name.as_str())) {
            let both = vars.contains(name) && secrets.contains(name);
            return Err(if both {
                invalid(format!("`{name}` is both a variable and a secret"))
                    .with_hint("A secret's value is never logged; a variable's is")
            } else {
                invalid(format!("`{name}` is listed twice"))
            });
        }
        Ok(Self { vars, secrets })
    }
}

/// Names in `${vars.NAME}` and `${secrets.NAME}`.
pub trait VariableName {
    /// `[A-Za-z_][A-Za-z0-9_]*`.
    fn is_variable_name(&self) -> bool;
}

impl VariableName for str {
    fn is_variable_name(&self) -> bool {
        let mut chars = self.chars();
        chars
            .next()
            .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
            && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
    }
}

/// Letters, digits, `-` and `_`: an environment's name is a file name (`env/<name>.env`) and a
/// `--env` argument as it is.
pub(crate) fn is_environment_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Defaults {
    /// How long a step waits for its element when it has no `timeoutMs`: 10 s (D14).
    pub timeout: Duration,
    /// How many clean runs in a row make a flow golden or verify a heal: 3.
    pub verification_runs: i64,
    /// How many times a run runs a failed flow again: 0 (D85).
    pub retries: u32,
}

impl Defaults {
    /// Fails with `CONFIG_INVALID` when the timeout or the runs aren't positive, or the retries
    /// are negative.
    pub fn new(
        timeout: Duration,
        verification_runs: i64,
        retries: i64,
    ) -> Result<Self, CrampetError> {
        if timeout.is_zero() {
            return Err(invalid("The timeout must be positive"));
        }
        if verification_runs <= 0 {
            return Err(invalid("There must be at least one verification run"));
        }
        let retries = u32::try_from(retries)
            .map_err(|_| invalid("Retries must be 0 or a small positive number"))?;
        Ok(Self {
            timeout,
            verification_runs,
            retries,
        })
    }
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(10),
            verification_runs: 3,
            retries: 0,
        }
    }
}

/// A prompt that isn't part of any journey (an app's rating prompt) and the button that answers
/// it, matched exactly in the device's language (D15, D29).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interruption {
    pub title: String,
    /// When set, the prompt's buttons must be exactly these, in order.
    pub buttons: Option<Vec<String>>,
    pub press: String,
}

impl Interruption {
    /// Fails with `CONFIG_INVALID` when `buttons` doesn't include `press`.
    pub fn new(
        title: impl Into<String>,
        buttons: Option<Vec<String>>,
        press: impl Into<String>,
    ) -> Result<Self, CrampetError> {
        let press = press.into();
        if let Some(buttons) = &buttons
            && !buttons.contains(&press)
        {
            return Err(invalid(format!(
                "`{press}` isn't one of the prompt's buttons ({})",
                buttons.join(", ")
            )));
        }
        Ok(Self {
            title: title.into(),
            buttons,
            press,
        })
    }
}

/// What a run keeps besides every step's snapshot (D26).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Evidence {
    pub screenshots: Screenshots,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Screenshots {
    /// Only of the screen a flow failed on (the default).
    #[default]
    Divergence,
    /// After every step, too.
    EveryStep,
}

keywords!(Screenshots { Divergence => "divergence", EveryStep => "every-step" });

// Healing

/// The heal policy (docs/07-healing.md, Heal policy). Heal sessions' budgets are the healer's,
/// under `agents`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Healing {
    pub mode: HealMode,
    /// Only consulted when `mode` is `auto`.
    pub auto_apply: AutoApply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HealMode {
    /// Failures aren't healed.
    Off,
    /// Verified heals become proposals for a human to accept (Q5, the default).
    #[default]
    Propose,
    /// Proposals `autoApply` allows are applied to the working tree.
    Auto,
}

keywords!(HealMode { Off => "off", Propose => "propose", Auto => "auto" });

/// Which proposals `mode: auto` applies without a human.
#[derive(Debug, Clone, PartialEq)]
pub struct AutoApply {
    /// The most patch operations a proposal may have: 2.
    pub max_ops: i64,
    /// `selector`, `fallback`, `waitFor`.
    pub allowed_ops: Vec<Change>,
    /// The least triage confidence, from 0 to 1: 0.9.
    pub min_confidence: f64,
}

impl AutoApply {
    /// Fails with `CONFIG_INVALID` when `max_ops` isn't positive or `min_confidence` isn't
    /// between 0 and 1.
    pub fn new(
        max_ops: i64,
        allowed_ops: Vec<Change>,
        min_confidence: f64,
    ) -> Result<Self, CrampetError> {
        if max_ops <= 0 {
            return Err(invalid("`maxOps` must be at least 1"));
        }
        if !(0.0..=1.0).contains(&min_confidence) {
            return Err(invalid("`minConfidence` must be between 0 and 1"));
        }
        Ok(Self {
            max_ops,
            allowed_ops,
            min_confidence,
        })
    }
}

impl Default for AutoApply {
    fn default() -> Self {
        Self {
            max_ops: 2,
            allowed_ops: vec![Change::Selector, Change::Fallback, Change::WaitFor],
            min_confidence: 0.9,
        }
    }
}

/// The kinds of change a heal may make (docs/07-healing.md, Pipeline step 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Selector,
    Fallback,
    /// A per-platform selector override.
    Override,
    WaitFor,
    /// An added `optional` step that dismisses something.
    OptionalStep,
    /// Inserted steps that reach the same intent (a new intermediate screen).
    InsertSteps,
    Scroll,
}

keywords!(Change {
    Selector => "selector",
    Fallback => "fallback",
    Override => "override",
    WaitFor => "waitFor",
    OptionalStep => "optionalStep",
    InsertSteps => "insertSteps",
    Scroll => "scroll",
});

// Agents

/// The agent roles of docs/06-agents.md §1, as `agents:` names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AgentRole {
    Planner,
    Operator,
    Synthesizer,
    Triage,
    Healer,
}

keywords!(AgentRole {
    Planner => "planner",
    Operator => "operator",
    Synthesizer => "synthesizer",
    Triage => "triage",
    Healer => "healer",
});

impl AgentRole {
    /// The budget of the session the role runs, for the roles that loop: the operator's authoring
    /// session, the healer's heal session (Q10). The others are single calls.
    pub fn default_budget(self) -> Option<Budget> {
        match self {
            AgentRole::Operator => Some(Budget::AUTHORING),
            AgentRole::Healer => Some(Budget::HEAL),
            AgentRole::Planner | AgentRole::Synthesizer | AgentRole::Triage => None,
        }
    }

    /// The role's settings when `agents:` doesn't mention it.
    pub fn default_agent(self) -> Agent {
        Agent {
            program: None,
            model: None,
            budget: self.default_budget(),
        }
    }

    /// `default_budget`, which a config's budget for the role starts from. Fails with
    /// `CONFIG_INVALID` for a single-call role, which has no budget.
    pub(crate) fn session_budget(self) -> Result<Budget, CrampetError> {
        self.default_budget().ok_or_else(|| {
            invalid(format!(
                "The {} is a single call; it has no budget",
                self.as_str()
            ))
            .with_hint("Budgets apply to the operator and the healer")
        })
    }
}

/// The coding agent a role runs on (#197). Claude Code is the only one until Codex (#198).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentProgram {
    #[default]
    Claude,
}

keywords!(AgentProgram { Claude => "claude" });

/// A role's agent, model and budget.
#[derive(Debug, Clone, PartialEq)]
pub struct Agent {
    /// The project's default when `None`.
    pub program: Option<AgentProgram>,
    /// One of the agent's aliases (`sonnet`) or a full model id; the role's default when `None`
    /// (D12). It names that agent's models, so `Agents::setting` drops it when `program` changes.
    pub model: Option<String>,
    /// `None` for single-call roles.
    pub budget: Option<Budget>,
}

impl Agent {
    /// `budget` is the role's default when `None`. Fails with `CONFIG_INVALID` when `role` is a
    /// single call and `budget` is set.
    pub fn new(
        role: AgentRole,
        program: Option<AgentProgram>,
        model: Option<String>,
        budget: Option<Budget>,
    ) -> Result<Self, CrampetError> {
        if budget.is_some() {
            role.session_budget()?;
        }
        Ok(Self {
            program,
            model,
            budget: budget.or_else(|| role.default_budget()),
        })
    }
}

/// Every role's settings: the defaults, with what `agents:` overrides.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Agents {
    /// Only the roles that differ from their default, so saying a default is the same as leaving
    /// it out.
    overrides: BTreeMap<AgentRole, Agent>,
    /// The agent a role runs on when it doesn't name one (`agents.default.agent`).
    pub default_program: AgentProgram,
}

impl Agents {
    pub fn new(overrides: BTreeMap<AgentRole, Agent>, default_program: AgentProgram) -> Self {
        let overrides = overrides
            .into_iter()
            .filter(|(role, agent)| *agent != role.default_agent())
            .collect();
        Self {
            overrides,
            default_program,
        }
    }

    /// The settings of `role`.
    pub fn get(&self, role: AgentRole) -> Agent {
        self.overrides
            .get(&role)
            .cloned()
            .unwrap_or_else(|| role.default_agent())
    }

    /// The agent `role` runs on.
    pub fn program(&self, role: AgentRole) -> AgentProgram {
        self.get(role).program.unwrap_or(self.default_program)
    }

    /// These settings with `role` on `program` and `model` (`None`: the defaults), its budget
    /// kept. The role's old model isn't carried to another agent, whose models it doesn't name.
    #[must_use]
    pub fn setting(
        &self,
        role: AgentRole,
        program: Option<AgentProgram>,
        model: Option<String>,
    ) -> Self {
        let current = self.get(role);
        let is_carried_over =
            program.unwrap_or(self.default_program) != self.program(role) && model == current.model;
        let mut overrides = self.overrides.clone();
        overrides.insert(
            role,
            Agent {
                program,
                model: if is_carried_over { None } else { model },
                budget: current.budget,
            },
        );
        Self::new(overrides, self.default_program)
    }
}

/// What one agent session may spend before it's stopped (`BUDGET_EXCEEDED`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Budget {
    pub max_turns: i64,
    pub max_usd: f64,
    pub max_time: Duration,
}

impl Budget {
    /// An authoring session's: 80 turns, $5, 20 minutes (Q10).
    pub const AUTHORING: Budget = Budget {
        max_turns: 80,
        max_usd: 5.0,
        max_time: Duration::from_mins(20),
    };
    /// A heal session's: 40 turns, $2, 10 minutes (Q10).
    pub const HEAL: Budget = Budget {
        max_turns: 40,
        max_usd: 2.0,
        max_time: Duration::from_mins(10),
    };

    /// Fails with `CONFIG_INVALID` when a limit isn't positive.
    pub fn new(max_turns: i64, max_usd: f64, max_time: Duration) -> Result<Self, CrampetError> {
        if max_turns <= 0 || max_usd <= 0.0 || max_usd.is_nan() || max_time.is_zero() {
            return Err(invalid("A budget's limits must be positive"));
        }
        Ok(Self {
            max_turns,
            max_usd,
            max_time,
        })
    }
}
