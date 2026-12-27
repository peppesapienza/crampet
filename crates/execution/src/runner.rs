//! `Runner`: runs flows deterministically, with no LLM ever (boundary 4).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use crampet_device::{DeviceId, DeviceLifecycle, DeviceSession, Interruption};
use crampet_flows::{Flow, FlowLibrary};
use crampet_primitives::{CrampetError, FlowId};

use crate::execution::{FlowExecution, Stop};
use crate::result::{RunEvent, RunResult, RunResultStatus, StepPath};
use crate::variables::Variables;

/// Runs flows deterministically: no LLM, ever (boundary 4). It drives one app on one device
/// through a `DeviceSession`, finds elements with `SelectorMatcher`, and stops at the first
/// failing step, keeping the evidence triage and healing start from.
///
/// - Every selector step waits for its element (D14); meanwhile known OS interruptions are
///   answered and any other prompt fails the step (D15).
/// - "Visible" means on screen (D27); acting needs only the element in the tree, since the
///   driver scrolls it in.
/// - Every step keeps its snapshot; screenshots as configured (D26). Typed text is never in
///   results or events.
#[derive(Clone)]
pub struct Runner {
    pub app: AppUnderTest,
    pub device: DeviceId,
    pub configuration: Configuration,
    pub(crate) lifecycle: Arc<dyn DeviceLifecycle>,
    pub(crate) flows: Arc<dyn FlowSource>,
}

impl std::fmt::Debug for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runner")
            .field("app", &self.app)
            .field("device", &self.device)
            .field("configuration", &self.configuration)
            .finish_non_exhaustive()
    }
}

/// The app a run drives: its id, and the build that `clearState` reinstalls.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AppUnderTest {
    /// The bundle id on iOS.
    pub app_id: String,
    /// The installable build (a `.app` bundle on iOS).
    pub build: PathBuf,
    /// Whether it was installed with no data and hasn't been launched since, so a flow whose
    /// preconditions clear its state has it already. Only for the first flow of a run.
    pub is_newly_installed: bool,
}

/// Where `runFlow` finds the flows it calls: the project's `FlowLibrary`, loaded once per run.
#[async_trait]
pub trait FlowSource: Send + Sync {
    /// `FLOW_INVALID` when there's no flow with `id`.
    async fn flow(&self, id: &FlowId) -> Result<Flow, CrampetError>;
}

#[async_trait]
impl FlowSource for FlowLibrary {
    async fn flow(&self, id: &FlowId) -> Result<Flow, CrampetError> {
        FlowLibrary::flow(self, id).cloned()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Configuration {
    /// How long a step waits for its element when it has no `timeoutMs` (D14).
    pub default_timeout: Duration,
    /// The prompts to answer while a step waits (D15): the project's, from `crampet.yaml`
    /// (`Engine` maps them). The OS's own are prevented instead (D28); the runner knows none.
    pub interruptions: Vec<Interruption>,
    pub screenshots: Screenshots,
}

impl Default for Configuration {
    fn default() -> Self {
        Self {
            default_timeout: Duration::from_secs(10),
            interruptions: Vec::new(),
            screenshots: Screenshots::Divergence,
        }
    }
}

/// When a run takes screenshots (D26). Every step keeps its snapshot either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Screenshots {
    /// Only of the screen a flow failed on.
    Divergence,
    /// After every step, too.
    EveryStep,
}

impl Screenshots {
    pub const ALL: [Screenshots; 2] = [Screenshots::Divergence, Screenshots::EveryStep];

    pub fn as_str(self) -> &'static str {
        match self {
            Screenshots::Divergence => "divergence",
            Screenshots::EveryStep => "everyStep",
        }
    }
}

impl Runner {
    pub fn new(
        app: AppUnderTest,
        device: DeviceId,
        lifecycle: Arc<dyn DeviceLifecycle>,
        flows: Arc<dyn FlowSource>,
        configuration: Configuration,
    ) -> Self {
        Self {
            app,
            device,
            configuration,
            lifecycle,
            flows,
        }
    }

    /// Runs `flow`'s preconditions, then its steps in order, until one fails. The app is launched
    /// only where the flow says so (`launchApp`), as Maestro does.
    ///
    /// - `session` drives the app on `device`. The run leaves it where it stopped, so healing can
    ///   pick the device up from there.
    /// - `events` hears about each step as it starts and finishes.
    ///
    /// Every failure ends the run with a divergence; dropping the future cancels it.
    ///
    /// # Panics
    /// When `session` drives another app than this runner's.
    pub async fn run(
        &self,
        flow: &Flow,
        session: &DeviceSession,
        variables: &Variables,
        events: &(dyn Fn(RunEvent) + Send + Sync),
    ) -> RunResult {
        assert_eq!(
            session.app_id(),
            self.app.app_id,
            "The session drives {}, not {}",
            session.app_id(),
            self.app.app_id
        );
        let mut execution = FlowExecution::new(self, session, events);
        let start = tokio::time::Instant::now();
        let stop = execution
            .run(flow, &StepPath::PRECONDITIONS, variables, &[])
            .await;
        let divergence = match &stop {
            Some(stop) => Some(execution.divergence(stop).await),
            None => None,
        };
        RunResult {
            flow_id: flow.id.clone(),
            status: stop.as_ref().map_or(RunResultStatus::Passed, Stop::status),
            duration: start.elapsed(),
            steps: execution.into_steps(),
            divergence,
        }
    }
}
