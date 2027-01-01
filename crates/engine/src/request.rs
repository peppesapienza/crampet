//! What `crampet run` asks for, and the run session it starts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crampet_device::{DeviceId, DeviceLocale};
use crampet_execution::{HealMode, Trigger};
use crampet_flows::Restriction;
use crampet_persistence::SessionFolder;
use crampet_primitives::{FlowId, RunId, SessionId};
use crampet_projects::config;

/// What `crampet run` asks for, and the app's Run button: which flows, in which environment, on
/// which device, and where the evidence goes. `Default` is what a plain `crampet run` uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRequest {
    /// `--flow`: the flows with these ids. With `tags`, the flows that match either; every flow
    /// when both are empty.
    pub flows: Vec<FlowId>,
    /// `--tag`: the flows with one of these tags.
    pub tags: Vec<String>,
    /// `--env`: an environment `crampet.yaml` declares; `None` runs without one (D41).
    pub environment: Option<String>,
    /// `--var NAME=value`: these `${vars.NAME}` win over the environment's (D40).
    pub variables: BTreeMap<String, String>,
    /// `--locale`: the device's language and region; `None` for `crampet.yaml`'s (D29).
    pub locale: Option<DeviceLocale>,
    /// A simulator to run on, by id, instead of the model `crampet.yaml` names.
    pub device: Option<DeviceId>,
    /// `--heal`: what may be done with failures once the run is over, which the run records;
    /// `None` for `crampet.yaml`'s `healing.mode`. The run itself never calls an agent.
    pub heal: Option<HealMode>,
    /// `--retries`: how many times a failed flow runs again; `None` for `crampet.yaml`'s (D85).
    pub retries: Option<u32>,
    pub trigger: Trigger,
    pub recording: Recording,
    pub keeps_driver: KeepsDriver,
    /// `--artifacts-dir`: the session's folder goes in this directory (`<dir>/<sessionId>/`), for
    /// CI to upload, instead of the machine's store.
    pub artifacts_directory: Option<PathBuf>,
}

impl Default for RunRequest {
    fn default() -> Self {
        Self {
            flows: Vec::new(),
            tags: Vec::new(),
            environment: None,
            variables: BTreeMap::new(),
            locale: None,
            device: None,
            heal: None,
            retries: None,
            trigger: Trigger::Cli,
            recording: Recording::Continuous,
            keeps_driver: KeepsDriver::No,
            artifacts_directory: None,
        }
    }
}

impl RunRequest {
    /// The mode the run records, `configured` being `crampet.yaml`'s. A CI run takes `auto`
    /// only from `--heal`: a change to the checkout is for the pipeline to ask for.
    pub(crate) fn heal_mode(&self, configured: config::HealMode) -> HealMode {
        self.heal.unwrap_or(match configured {
            config::HealMode::Off => HealMode::Off,
            config::HealMode::Auto if self.trigger != Trigger::Ci => HealMode::Auto,
            config::HealMode::Propose | config::HealMode::Auto => HealMode::Propose,
        })
    }
}

/// How a session records the device's screen into its frame track (D81). A capture costs the
/// on-device runner ~125 ms of CPU, so fewer of them make a cheaper run (#358).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Recording {
    /// No track; the replay shows the steps' snapshots.
    Off,
    /// A picture for each step, and after 5 s without one: what changes and changes back between
    /// two steps is missed.
    Steps,
    /// A few pictures a second.
    #[default]
    Continuous,
}

/// Whether a session may use the driver the last such session on its device left, and leaves its own
/// for the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeepsDriver {
    #[default]
    No,
    /// In this process (ADR-0019), for a caller that stays open and ends with `Engine::shutdown`.
    InProcess,
    /// In the background service (ADR-0020), unless this machine's setting is off
    /// (`Engine::keeps_simulator_ready`) or there's no service to be had.
    InBackground,
}

/// A run session that has started: what `start_run` returns. Its progress and results are the
/// session's events (`Engine::events`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunHandle {
    pub session: SessionId,
    /// The run's id. The index has the run only once the device is ready (`runStarted`): a
    /// session whose build or device fails ends with no run.
    pub run: RunId,
    /// The session's folder: `events.ndjson` and the evidence in `artifacts/`.
    pub folder: SessionFiles,
    /// The flows it runs, in order.
    pub flows: Vec<FlowId>,
    /// The flows the selection picked that can't run in the run's environment (D41): skipped,
    /// not failed.
    pub skipped: Vec<Restriction>,
}

/// Where a session keeps its files: its event log and its evidence (D30, D42). Engine's own
/// value, so the app and the CLI never use Persistence (ADR-0015).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionFiles {
    pub path: PathBuf,
}

impl SessionFiles {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn folder(&self) -> SessionFolder {
        SessionFolder::new(&self.path)
    }

    /// The append-only event log, the source of truth for the session.
    pub fn events(&self) -> PathBuf {
        self.folder().events()
    }

    /// Screenshots, snapshots, crash reports and other evidence, named by D30 for a run.
    pub fn artifacts(&self) -> PathBuf {
        self.folder().artifacts()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl From<&SessionFolder> for SessionFiles {
    fn from(folder: &SessionFolder) -> Self {
        Self::new(folder.path())
    }
}
