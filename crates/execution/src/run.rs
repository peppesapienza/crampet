//! The `Run` aggregate and run history (D23).

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use crampet_device::{DeviceLocale, OsVersion};
use crampet_primitives::wire::iso8601;
use crampet_primitives::{
    CrampetError, FlowId, FlowSnapshotId, Platform, ProjectId, RunId, SessionId, SystemService,
};
use serde::{Deserialize, Serialize};

use crate::result::{RunResult, RunResultStatus, StepPath, StepStatus, StepWarning};

/// One execution of a selection of flows against one build on one device. Its flows' results
/// are recorded as they finish (`RunRepository::append`); a finished run is immutable.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: RunId,
    #[serde(rename = "projectID")]
    pub project_id: ProjectId,
    /// The run session whose folder holds the run's event log and evidence.
    #[serde(rename = "sessionID")]
    pub session_id: SessionId,
    pub setup: RunSetup,
    #[serde(with = "iso8601")]
    pub started_at: SystemTime,
    pub status: RunStatus,
    /// `None` while it runs.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "optional_date"
    )]
    pub finished_at: Option<SystemTime>,
}

impl Run {
    /// A new run, running.
    pub fn new(
        project_id: ProjectId,
        session_id: SessionId,
        setup: RunSetup,
        started_at: SystemTime,
    ) -> Self {
        Self {
            id: RunId::new(),
            project_id,
            session_id,
            setup,
            started_at,
            status: RunStatus::Running,
            finished_at: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunStatus {
    Running,
    /// Every selected flow ran, whatever their results.
    Completed,
    /// The run couldn't go on: the build, the device or the driver failed.
    Error,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Trigger {
    Cli,
    App,
    Ci,
}

/// What the run did with failures, as `crampet.yaml` `healing.mode` spells it
/// (docs/07-healing.md); Engine maps Healing's mode to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HealMode {
    Off,
    Propose,
    Auto,
}

/// The source the app was built from, when the project is a git repo.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub commit: String,
    /// Whether the working tree had changes the commit doesn't hold.
    pub is_dirty: bool,
}

/// What a run is pinned to: where it ran, what it ran against and how it was started. Triage
/// reads it (an `environment` failure, "fails only on iOS 26"), and so does the code surgeon
/// ("the last green build", docs/07-healing.md).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSetup {
    pub platform: Platform,
    /// The simulator's own name, e.g. `iPhone 17` or `Crampet iPhone 17 (iOS 27.0)` for one a
    /// run created; not its id, which means nothing on another machine.
    pub device_name: String,
    pub os_name: String,
    pub os_version: OsVersion,
    pub locale: DeviceLocale,
    /// The system services the simulator went without (D84), to tell a failure they cause. In the
    /// session's log only, not in the index.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub services_off: BTreeSet<SystemService>,
    /// The fingerprint of the app it ran, a hash of the built app (D47), when it built one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<Revision>,
    pub trigger: Trigger,
    /// The project environment the run used, e.g. `staging`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    pub heal_mode: HealMode,
}

/// What run history keeps of one flow's run: its `RunResult` without the evidence, which stays
/// in the run session's `artifacts/` folder (D30), plus the version of every flow that ran (D23).
/// Durations are kept to the millisecond.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedResult {
    pub run_id: RunId,
    pub flow_id: FlowId,
    /// The canonical text of `flow_id` that ran.
    pub version: FlowSnapshotId,
    /// The versions of the flows it called with `runFlow`, at any depth.
    pub called_versions: HashMap<FlowId, FlowSnapshotId>,
    pub status: RunResultStatus,
    pub duration: Duration,
    pub finished_at: SystemTime,
    /// The step it stopped at; `None` when it passed.
    pub stopped_at: Option<StepPath>,
    /// Why it stopped; `None` when it passed.
    pub error: Option<CrampetError>,
    pub steps: Vec<RecordedStep>,
}

/// What run history keeps of one step: its `StepResult` without the snapshot and screenshot,
/// and its duration to the millisecond.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RecordedStep {
    pub path: StepPath,
    pub flow_id: FlowId,
    pub status: StepStatus,
    pub duration: Duration,
    pub warnings: Vec<StepWarning>,
    pub error: Option<CrampetError>,
}

/// Run history: runs, the results of their flows and the flow versions that ran (D23).
/// Persistence implements it over `crampet.sqlite`, a rebuildable index (D37). Only Engine
/// writes.
#[async_trait]
pub trait RunRepository: Send + Sync {
    /// Records a run as it starts. Its project must have been recorded.
    async fn insert(&self, run: &Run) -> Result<(), CrampetError>;

    /// Records one flow's result, after the run's earlier ones. `flows` holds the canonical text
    /// (`Flow::yaml`) of every flow that ran (`result.flows_that_ran()`); each distinct text is
    /// stored once and the result points to its version. Fails with `INVALID_ARGS` when the run
    /// isn't running or a flow that ran has no text.
    async fn append(
        &self,
        result: &RunResult,
        flows: &HashMap<FlowId, String>,
        finished_at: SystemTime,
        run: &RunId,
    ) -> Result<RecordedResult, CrampetError>;

    /// Records how a running run ended. Fails with `INVALID_ARGS` when it isn't running or
    /// `status` is `Running`.
    async fn finish(
        &self,
        run: &RunId,
        status: RunStatus,
        at: SystemTime,
    ) -> Result<(), CrampetError>;

    async fn run(&self, id: &RunId) -> Result<Option<Run>, CrampetError>;

    /// The run a session ran, if it got as far as recording one.
    async fn run_in_session(&self, session: &SessionId) -> Result<Option<Run>, CrampetError>;

    /// A run's results, in the order its flows ran.
    async fn results(&self, run: &RunId) -> Result<Vec<RecordedResult>, CrampetError>;

    /// A project's runs, newest first.
    async fn runs(&self, project: &ProjectId, limit: usize) -> Result<Vec<Run>, CrampetError>;

    /// A flow's results in a project, newest first; with `status`, only those (`Passed` takes
    /// `Flaky` too: the flow did pass), and with
    /// `finished_by`, only those finished by then. The last green result is
    /// `history(flow, project, Some(Passed), None, 1)`.
    async fn history(
        &self,
        flow: &FlowId,
        project: &ProjectId,
        status: Option<RunResultStatus>,
        finished_by: Option<SystemTime>,
        limit: usize,
    ) -> Result<Vec<RecordedResult>, CrampetError>;

    /// The newest result of each flow that has one in a project.
    async fn latest_results(
        &self,
        project: &ProjectId,
    ) -> Result<HashMap<FlowId, RecordedResult>, CrampetError>;

    async fn flow_text(&self, snapshot: FlowSnapshotId) -> Result<Option<String>, CrampetError>;
}

/// `Option<Date>` as `iso8601`.
mod optional_date {
    use std::time::SystemTime;

    use crampet_primitives::wire::iso8601;
    use serde::{Deserialize, Deserializer, Serializer};

    #[expect(clippy::ref_option, reason = "serde's `with` signature")]
    pub(super) fn serialize<S: Serializer>(
        date: &Option<SystemTime>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match date {
            Some(date) => serializer.collect_str(&iso8601::format(*date)),
            None => serializer.serialize_none(),
        }
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<SystemTime>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|raw| {
                iso8601::parse(&raw)
                    .ok_or_else(|| serde::de::Error::custom(format!("not an ISO 8601 date: {raw}")))
            })
            .transpose()
    }
}
