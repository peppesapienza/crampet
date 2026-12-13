//! Whether this machine has what Crampet needs.
//!
//! The adapters that own each tool do the probing and say what's wrong (device-ios for Xcode,
//! simctl and the driver build, agents for `claude`); this module only runs the checks and
//! decides what's skipped. Until those adapters are ported (#297, M6), the probe's types are
//! this module's own, shaped like theirs, and the live probe reports what isn't ported.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use async_trait::async_trait;
use crampet_device::DeviceInfo;
use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;
use tokio::sync::mpsc;

use crate::Engine;

/// `CRAMPET_DRIVER_SOURCES`: a Crampet checkout to build the driver from (D55).
pub const SOURCES_VARIABLE: &str = "CRAMPET_DRIVER_SOURCES";

/// What `doctor` found about this machine: one check per tool Crampet needs, each with what to
/// do when it failed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DoctorReport {
    /// In the order they're shown: the tools runs need, then those only agents need.
    pub checks: Vec<Check>,
}

/// What the checks add up to, for the front-ends to word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// Runs and agents work (warnings aside).
    Ready,
    /// Runs work; the agents (author, healing) need the fixes.
    ReadyForRuns,
    /// Something every run needs failed.
    NotReady,
}

impl DoctorReport {
    pub fn new(checks: Vec<Check>) -> Self {
        Self { checks }
    }

    /// The report of checks that came in as they finished, put in the order they're shown.
    pub fn unordered(checks: impl IntoIterator<Item = Check>) -> Self {
        let mut checks: Vec<Check> = checks.into_iter().collect();
        checks.sort_by_key(|check| check.item.order());
        Self { checks }
    }

    /// Whether every check that runs need passed or only warned. `crampet doctor` exits 2 when
    /// not.
    pub fn can_run(&self) -> bool {
        self.checks
            .iter()
            .all(|check| check.item.requirement() != Requirement::Runs || check.status.is_usable())
    }

    /// Whether every check passed or only warned, those agents need (author, heal) included.
    pub fn all_passed(&self) -> bool {
        self.checks.iter().all(|check| check.status.is_usable())
    }

    pub fn has_warnings(&self) -> bool {
        self.checks
            .iter()
            .any(|check| check.status == Status::Warned)
    }

    pub fn verdict(&self) -> Verdict {
        if self.all_passed() {
            Verdict::Ready
        } else if self.can_run() {
            Verdict::ReadyForRuns
        } else {
            Verdict::NotReady
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Check {
    pub item: Item,
    pub status: Status,
    /// What was found (`Xcode 27.0 (27A266a)`) or what went wrong.
    pub summary: String,
    /// What to do about a failure.
    pub hint: Option<String>,
}

impl Check {
    pub fn new(item: Item, status: Status, summary: impl Into<String>) -> Self {
        Self {
            item,
            status,
            summary: summary.into(),
            hint: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Item {
    /// The selected Xcode, and whether it's new enough.
    Xcode,
    /// The iOS simulators that can boot.
    Simulators,
    /// Where `CrampetDriver` is, built or as sources, and why there (D55).
    DriverLocation,
    /// Building `CrampetDriver` or finding it in the cache; for an install's built driver, whether
    /// the selected Xcode built it.
    Driver,
    /// The `claude` CLI and its version.
    ClaudeCode,
    /// An API key or a Claude login that answers a real request (ADR-0012).
    AgentSignIn,
}

impl Item {
    pub const ALL: [Item; 6] = [
        Item::Xcode,
        Item::Simulators,
        Item::DriverLocation,
        Item::Driver,
        Item::ClaudeCode,
        Item::AgentSignIn,
    ];

    fn order(self) -> usize {
        Self::ALL.iter().position(|item| *item == self).unwrap_or(0)
    }

    pub fn title(self) -> &'static str {
        match self {
            Item::Xcode => "Xcode",
            Item::Simulators => "Simulators",
            Item::DriverLocation => "Driver location",
            Item::Driver => "CrampetDriver",
            Item::ClaudeCode => "Claude Code",
            Item::AgentSignIn => "Agent sign-in",
        }
    }

    /// What the check looks at, for a front-end to show while it runs.
    pub fn purpose(self) -> &'static str {
        match self {
            Item::Xcode => "The selected Xcode, and whether it's new enough",
            Item::Simulators => "The iOS simulators that can boot",
            Item::DriverLocation => "Where CrampetDriver, which drives the app, is",
            Item::Driver => {
                "CrampetDriver built for this Xcode, which the first time takes a moment"
            }
            Item::ClaudeCode => "The `claude` command the agents run",
            Item::AgentSignIn => "That Claude answers a request with your login or API key",
        }
    }

    pub fn requirement(self) -> Requirement {
        match self {
            Item::Xcode | Item::Simulators | Item::DriverLocation | Item::Driver => {
                Requirement::Runs
            }
            Item::ClaudeCode | Item::AgentSignIn => Requirement::Agents,
        }
    }

    /// Failed with `error`'s message and hint.
    fn failed(self, error: CrampetError) -> Check {
        Check {
            item: self,
            status: Status::Failed,
            summary: error.message,
            hint: error.hint,
        }
    }

    fn skipped(self, needing: Item) -> Check {
        Check::new(self, Status::Skipped, format!("Needs {}", needing.title()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    Passed,
    /// Usable, but worth a look; doesn't change the exit code. An install's driver built with
    /// another Xcode: whether it runs isn't measured yet (#145).
    Warned,
    Failed,
    /// Not checked, because a check it depends on failed.
    Skipped,
}

impl Status {
    fn is_usable(self) -> bool {
        matches!(self, Status::Passed | Status::Warned)
    }
}

/// What can't work without the item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Requirement {
    /// Every run, deterministic ones included.
    Runs,
    /// Only agents: `crampet author` and healing. Runs with `--heal off` work without it
    /// (boundary 4).
    Agents,
}

/// The selected Xcode, as device-ios's `Xcode` describes it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Xcode {
    pub developer_directory: PathBuf,
    /// Marketing version, e.g. `27.0`.
    pub version: String,
    /// e.g. `27A266a`.
    pub build_version: String,
}

impl Xcode {
    pub const MINIMUM_MAJOR_VERSION: u32 = 27;

    /// `TOOLCHAIN_MISSING` when this Xcode is older than `MINIMUM_MAJOR_VERSION`.
    pub fn check_supported(&self) -> Result<(), CrampetError> {
        let major = self
            .version
            .split('.')
            .next()
            .and_then(|major| major.parse::<u32>().ok());
        if major.is_some_and(|major| major >= Self::MINIMUM_MAJOR_VERSION) {
            return Ok(());
        }
        Err(CrampetError::new(
            Code::ToolchainMissing,
            format!(
                "Xcode {} ({}) is too old: Crampet needs Xcode {} or later",
                self.version,
                self.build_version,
                Self::MINIMUM_MAJOR_VERSION
            ),
        )
        .with_hint(format!(
            "Install Xcode {} or later and select it with `sudo xcode-select -s \
             /Applications/Xcode.app`.",
            Self::MINIMUM_MAJOR_VERSION
        )))
    }
}

/// Where the driver is, as device-ios's `DriverBuild.Sources` describes it (D55).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DriverSources {
    pub root: PathBuf,
    pub origin: Origin,
    /// An install's built driver (its `.xctestrun`), used as it is; `None` for sources.
    pub products: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    /// `CRAMPET_DRIVER_SOURCES`.
    Environment,
    /// `../share/crampet/driver` next to the executable: a Homebrew-style prefix (#138).
    Share,
    /// `../Resources/driver` next to the executable: the app bundle's copy (#138).
    AppResources,
    /// The checkout crampet was built in.
    Checkout,
}

impl DriverSources {
    /// What's there and why, after its path.
    fn reason(&self) -> String {
        let form = if self.products.is_none() {
            "sources"
        } else {
            "built driver"
        };
        match self.origin {
            Origin::Environment => format!("set by {SOURCES_VARIABLE}"),
            Origin::Share => {
                format!("{form} installed next to crampet, in ../share/crampet/driver")
            }
            Origin::AppResources => format!("{form} in the app bundle, ../Resources/driver"),
            Origin::Checkout => format!(
                "the checkout crampet was built in (no {SOURCES_VARIABLE}, none installed next \
                 to crampet)"
            ),
        }
    }
}

/// The Xcode that built an install's driver.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BuiltWith {
    pub version: String,
    pub build_version: String,
}

/// The `claude` CLI that agents would run.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClaudeCodeInstall {
    pub executable: PathBuf,
    /// e.g. `2.1.289`.
    pub version: String,
}

/// What the agents' sign-in check found answering.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WorkingSignIn {
    /// The login's account details (`me@example.com`, `Claude Max`); `None` directory is the
    /// user's own `~/.claude`.
    ClaudeLogin {
        account: Vec<String>,
        config_directory: Option<PathBuf>,
    },
    ApiKey,
    /// The provider's title, `Amazon Bedrock`.
    CloudProvider(String),
}

impl WorkingSignIn {
    fn summary(&self) -> String {
        match self {
            WorkingSignIn::ClaudeLogin {
                account,
                config_directory,
            } => {
                let account = account.join(", ");
                let place = config_directory
                    .as_ref()
                    .map_or_else(|| "~/.claude".to_owned(), |path| path.display().to_string());
                let account = if account.is_empty() {
                    String::new()
                } else {
                    format!(" ({account})")
                };
                format!("The Claude login{account} in {place} works")
            }
            WorkingSignIn::ApiKey => "The Anthropic API key works".to_owned(),
            WorkingSignIn::CloudProvider(title) => format!("{title} works"),
        }
    }
}

/// What `doctor` asks this machine's tools; faked in tests.
#[async_trait]
pub trait DoctorProbe: Send + Sync {
    /// `TOOLCHAIN_MISSING` when there's no Xcode.
    async fn xcode(&self) -> Result<Xcode, CrampetError>;
    /// The iOS simulators that can boot; `DEVICE_NOT_FOUND` when there's none.
    async fn simulators(&self) -> Result<Vec<DeviceInfo>, CrampetError>;
    fn driver_location(&self) -> Result<DriverSources, CrampetError>;
    /// Builds the driver unless the cache has it, and says whether it had it.
    async fn build_driver(
        &self,
        sources: &DriverSources,
        xcode: &Xcode,
    ) -> Result<bool, CrampetError>;
    fn xcode_that_built(&self, products: &std::path::Path) -> Result<BuiltWith, CrampetError>;
    /// `AGENT_BACKEND_UNAVAILABLE` when `claude` isn't found or doesn't run.
    async fn claude_code(&self) -> Result<ClaudeCodeInstall, CrampetError>;
    /// Sends `claude` a real request with the authentication a run would use.
    async fn check_sign_in(&self) -> Result<WorkingSignIn, CrampetError>;
}

/// A `doctor` in progress: its checks as they finish, or the whole report. Use one of the two,
/// as each reads the checks.
#[derive(Debug)]
pub struct DoctorRun {
    checks: mpsc::UnboundedReceiver<Check>,
}

impl DoctorRun {
    /// The next check to finish; `None` after the last. Dropping the run stops the checks.
    pub async fn next(&mut self) -> Option<Check> {
        self.checks.recv().await
    }

    /// Waits for every check.
    pub async fn report(mut self) -> DoctorReport {
        let mut checks = Vec::new();
        while let Some(check) = self.next().await {
            checks.push(check);
        }
        DoctorReport::unordered(checks)
    }
}

impl Engine {
    /// Checks Xcode, the simulators, where `CrampetDriver` is and its build, the `claude` CLI and
    /// the agents' sign-in. The checks start at once: follow them as they finish with `next`, or
    /// wait for all of them with `report`. Needs a Tokio runtime.
    pub fn doctor(&self) -> DoctorRun {
        Doctor::new(self.host_probe()).checks()
    }

    /// The real tools, with the environment and the driver cache runs use.
    pub(crate) fn host_probe(&self) -> Arc<dyn DoctorProbe> {
        Arc::new(crate::live::HostProbe::new(
            self.configuration(),
            self.claude_setup(),
        ))
    }
}

/// Runs the checks and turns what the probe found into a report.
pub struct Doctor {
    probe: Arc<dyn DoctorProbe>,
}

impl std::fmt::Debug for Doctor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Doctor")
    }
}

impl Doctor {
    pub fn new(probe: Arc<dyn DoctorProbe>) -> Self {
        Self { probe }
    }

    /// `report` as a stream of its checks. The checks run as a task of their own until the run
    /// is dropped, which stops them.
    pub fn checks(self) -> DoctorRun {
        let (sender, receiver) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let stop = sender.clone();
            tokio::select! {
                _ = self.report_each(move |check| { let _ = sender.send(check); }) => {}
                () = stop.closed() => {}
            }
        });
        DoctorRun { checks: receiver }
    }

    pub async fn report(&self) -> DoctorReport {
        self.report_each(|_| {}).await
    }

    /// The agent checks and the simulators start at once; the driver check waits for Xcode and
    /// the driver's location. Without Xcode neither it nor the simulators are checked; the
    /// location still is. `on_check` gets each check as it finishes.
    pub async fn report_each(&self, on_check: impl Fn(Check) + Send + Sync) -> DoctorReport {
        let started = std::time::Instant::now();
        let on_check = &on_check;
        let agents = self.agent_checks(on_check);
        let simulators = self.simulators_check();
        let rest = async {
            let sources = self.probe.driver_location();
            let xcode = self.probe.xcode().await;
            let driver = async {
                let check = self.driver_check(&sources, &xcode).await;
                on_check(check.clone());
                check
            };
            let xcode_check = xcode_check(&xcode);
            on_check(xcode_check.clone());
            let location = driver_location_check(&sources);
            on_check(location.clone());
            let driver = driver.await;
            (xcode.is_ok(), xcode_check, location, driver)
        };
        let ((has_xcode, xcode_check, location, driver), simulators, agents) =
            tokio::join!(rest, simulators, agents);
        let simulators = if has_xcode {
            simulators
        } else {
            Item::Simulators.skipped(Item::Xcode)
        };
        on_check(simulators.clone());
        let mut checks = vec![xcode_check, simulators, location, driver];
        checks.extend(agents);
        let report = DoctorReport::new(checks);
        tracing::info!(
            verdict = ?report.verdict(),
            checks = report.checks.len(),
            elapsed_ms = crate::elapsed_ms(started),
            "doctor finished"
        );
        report
    }

    async fn simulators_check(&self) -> Check {
        let simulators = match self.probe.simulators().await {
            Ok(simulators) => simulators,
            Err(error) => return Item::Simulators.failed(error),
        };
        let mut runtimes: BTreeMap<String, usize> = BTreeMap::new();
        for simulator in &simulators {
            *runtimes
                .entry(format!("{} {}", simulator.os_name, simulator.os_version))
                .or_default() += 1;
        }
        let runtimes: Vec<String> = runtimes
            .iter()
            .map(|(runtime, count)| format!("{runtime} ({count})"))
            .collect();
        Check::new(
            Item::Simulators,
            Status::Passed,
            format!("{} available: {}", simulators.len(), runtimes.join(", ")),
        )
    }

    async fn driver_check(
        &self,
        sources: &Result<DriverSources, CrampetError>,
        xcode: &Result<Xcode, CrampetError>,
    ) -> Check {
        let Ok(xcode) = xcode else {
            return Item::Driver.skipped(Item::Xcode);
        };
        let Ok(sources) = sources else {
            return Item::Driver.skipped(Item::DriverLocation);
        };
        if let Some(products) = &sources.products {
            return self.built_driver_check(products, xcode);
        }
        let start = Instant::now();
        let was_cached = match self.probe.build_driver(sources, xcode).await {
            Ok(was_cached) => was_cached,
            Err(error) => return Item::Driver.failed(error),
        };
        let summary = if was_cached {
            "Built for this Xcode (cached)".to_owned()
        } else {
            format!("Built for this Xcode in {}s", start.elapsed().as_secs())
        };
        Check::new(Item::Driver, Status::Passed, summary)
    }

    /// An install's driver is used as it is, so this diagnoses and never rebuilds (D55): the
    /// selected Xcode may not be the one that built it.
    fn built_driver_check(&self, products: &std::path::Path, xcode: &Xcode) -> Check {
        let built_with = match self.probe.xcode_that_built(products) {
            Ok(built_with) => built_with,
            Err(error) => return Item::Driver.failed(error),
        };
        let built = format!(
            "Xcode {} ({})",
            built_with.version, built_with.build_version
        );
        if built_with.build_version != xcode.build_version {
            return Check {
                item: Item::Driver,
                status: Status::Warned,
                summary: format!(
                    "Built with {built}, but Xcode {} ({}) is selected",
                    xcode.version, xcode.build_version
                ),
                hint: Some(format!(
                    "Runs use it anyway, and one that doesn't start fails with its log: whether \
                     the driver carries across Xcode versions isn't measured yet. To be sure, \
                     select {built} with `sudo xcode-select -s`, update crampet, or set \
                     {SOURCES_VARIABLE} to a Crampet checkout to build the driver with this Xcode"
                )),
            };
        }
        Check::new(
            Item::Driver,
            Status::Passed,
            format!("Built with {built}, the selected one"),
        )
    }

    /// Claude Code, then the sign-in, which needs it.
    async fn agent_checks(&self, on_check: &(impl Fn(Check) + Send + Sync)) -> Vec<Check> {
        let claude = match self.probe.claude_code().await {
            Ok(claude) => claude,
            Err(error) => {
                let checks = vec![
                    Item::ClaudeCode.failed(error),
                    Item::AgentSignIn.skipped(Item::ClaudeCode),
                ];
                checks.iter().cloned().for_each(on_check);
                return checks;
            }
        };
        let installed = Check::new(
            Item::ClaudeCode,
            Status::Passed,
            format!("{} at {}", claude.version, claude.executable.display()),
        );
        on_check(installed.clone());
        let signed_in = match self.probe.check_sign_in().await {
            Ok(working) => Check::new(Item::AgentSignIn, Status::Passed, working.summary()),
            Err(error) => Item::AgentSignIn.failed(error),
        };
        on_check(signed_in.clone());
        vec![installed, signed_in]
    }
}

fn xcode_check(found: &Result<Xcode, CrampetError>) -> Check {
    let xcode = match found {
        Ok(xcode) => xcode,
        Err(error) => return Item::Xcode.failed(error.clone()),
    };
    if let Err(error) = xcode.check_supported() {
        return Item::Xcode.failed(error);
    }
    Check::new(
        Item::Xcode,
        Status::Passed,
        format!("Xcode {} ({})", xcode.version, xcode.build_version),
    )
}

fn driver_location_check(sources: &Result<DriverSources, CrampetError>) -> Check {
    match sources {
        Ok(sources) => Check::new(
            Item::DriverLocation,
            Status::Passed,
            format!("{}: {}", sources.root.display(), sources.reason()),
        ),
        Err(error) => Item::DriverLocation.failed(error.clone()),
    }
}
