//! A heal session's work, once `start_heal` has checked its inputs (docs/07-healing.md,
//! Pipeline). `HealSession` decides and this acts: in each state it runs what the state asks for
//! and feeds the result back.
//!
//! - `reproducing`: the build and the device as a run's (`device`), then the failed flow once.
//! - `triaging`: the Triager, on the redacted screens (`agents`).
//! - `healing`: the Healer, on the device where the last run left it.
//! - `verifying`: the flow with the repairs, `defaults.verificationRuns` times.
//!
//! A failure the rules class ends the session with no device and no agent. The driver and the
//! agents' tools are stopped at the end, whatever happens; `record` logs what the session says.

mod agents;
mod device;
pub(crate) mod live;
pub(crate) mod ports;
pub(crate) mod record;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use crampet_agents::AgentBackend;
use crampet_device::{DeviceSpec, LaunchedDriver};
use crampet_execution::Variables;
use crampet_flows::{Flow, FlowLibrary};
use crampet_healing::session::{Input, State};
use crampet_healing::{HealRecord, HealRepository, HealSession, Repairs};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Platform, SecretRedaction, SessionId};
use crampet_projects::{Project, SecretProvider};

use self::device::Device;
use self::ports::{HealAgents, HealLog, HealingAdapters};
use crate::kept_drivers::{Keeper, ReusableDriver};
use crate::live_session::LiveSession;
use crate::request::KeepsDriver;
use crate::{Engine, elapsed_ms};

pub(crate) struct HealPipeline {
    pub(crate) engine: Engine,
    pub(crate) project: Project,
    pub(crate) platform: Platform,
    pub(crate) app_id: String,
    pub(crate) device: DeviceSpec,
    pub(crate) keeps_driver: KeepsDriver,
    /// Set when the request keeps its driver.
    pub(crate) keeper: Option<Keeper>,
    pub(crate) library: FlowLibrary,
    /// The flow that failed, as the project has it.
    pub(crate) flow: Flow,
    pub(crate) variables: Variables,
    pub(crate) secrets: Secrets,
    /// The healed run's session, which "last green" is counted from.
    pub(crate) run_session: SessionId,
    pub(crate) run_build: Option<String>,
    pub(crate) healing: Arc<dyn HealingAdapters>,
    /// `None` for a session the rules end, which needs no agent.
    pub(crate) backend: Option<Arc<dyn AgentBackend>>,
    pub(crate) repository: Arc<dyn HealRepository>,
    /// What the repository was told at the start.
    pub(crate) record: HealRecord,
    pub(crate) log: Arc<LiveSession>,
}

/// The environment's secrets, and what hides them.
pub(crate) struct Secrets {
    pub(crate) values: BTreeMap<String, String>,
    pub(crate) provider: Arc<dyn SecretProvider>,
    pub(crate) redaction: SecretRedaction,
}

/// What the session holds while it works, which outlives a cancelled step.
struct Work {
    session: HealSession,
    /// A driver that is up, from the moment it is, so a cancel can stop it.
    driver: Mutex<Option<Arc<dyn LaunchedDriver>>>,
    reusable: Option<ReusableDriver>,
    device: Option<Device>,
    agents: Option<Box<dyn HealAgents>>,
    /// How many times the failed flow has run.
    runs: u32,
    /// Held until the device is let go, so the next heal finds it free.
    turn: Option<tokio::sync::OwnedMutexGuard<()>>,
    /// Why the session failed or is an environment issue.
    error: Option<CrampetError>,
    /// Set once the session has its turn.
    log: Option<Arc<HealLog>>,
    deadline: tokio::time::Instant,
}

impl HealPipeline {
    /// Runs the session to its end, whatever happens; `LiveSession::request_cancel` ends it
    /// `cancelled`.
    pub(crate) async fn execute(self, session: HealSession) {
        let started = std::time::Instant::now();
        let mut work = Work {
            session,
            driver: Mutex::new(None),
            reusable: None,
            device: None,
            agents: None,
            runs: 0,
            turn: None,
            error: None,
            log: None,
            deadline: tokio::time::Instant::now(),
        };
        let mut cancelled = self.log.cancelled();
        // Dropping the work's future on a cancel stops whatever it awaits; cleanup comes after.
        let ended = tokio::select! {
            biased;
            _ = cancelled.wait_for(|cancelled| *cancelled) => None,
            result = self.drive(&mut work) => Some(result),
        };
        // What the session couldn't take, or the log: it's over either way.
        let is_over = work.session.state().is_terminal();
        let failure = match ended {
            Some(Ok(())) => None,
            Some(Err(error)) if is_over => Some(error),
            Some(Err(error)) => {
                let error = error.redacting(&self.secrets.redaction);
                self.take(&mut work, Input::Fail(error)).err()
            }
            None if is_over => None,
            None => self.take(&mut work, Input::Cancel).err(),
        };
        // The tools first: they act through the driver, which may be kept for another session.
        if let Some(agents) = work.agents.take() {
            agents.stop().await;
        }
        self.log.device_stopped();
        self.stop_device(&mut work).await;
        let cost = work.log.as_ref().map_or(0.0, |log| log.cost_usd());
        let ending = self.finish(&work, cost).await.err().or(failure);
        tracing::info!(
            session = %self.log.id,
            state = %work.session.state(),
            cost_usd = cost,
            elapsed_ms = elapsed_ms(started),
            "heal ended"
        );
        self.engine.drop_session(&self.log, ending.is_none());
        self.log.end(ending.as_ref());
    }

    /// Fails only when the session can't go on as it is (an input it refuses, a log that can't be
    /// written); what the build, the device and the agents fail with moves the session.
    async fn drive(&self, work: &mut Work) -> Result<(), CrampetError> {
        if work.session.state().is_terminal() {
            return Ok(());
        }
        // One heal at a time: they share a device (ADR-0021).
        work.turn = Some(self.engine.healing_turn().lock_owned().await);
        self.begin(work);
        while !work.session.state().is_terminal() {
            let input = match work.session.state() {
                State::Reproducing => self.reproduce(work).await?,
                State::Triaging => self.triage(work).await?,
                State::Healing => self.heal(work).await?,
                State::Verifying => self.verify(work).await?,
                state => return Err(lost(&format!("work to do while {state}"))),
            };
            self.take(work, input)?;
        }
        Ok(())
    }

    /// Feeds `input` to the session and logs what it did.
    fn take(&self, work: &mut Work, input: Input) -> Result<(), CrampetError> {
        let events = work.session.handle(input)?;
        self.log_events(work, &events)
    }

    /// The flows of the project with `repairs` in place, in memory only.
    fn repaired(&self, repairs: &Repairs) -> Result<FlowLibrary, CrampetError> {
        repairs
            .iter()
            .try_fold(self.library.clone(), |library, repair| {
                Ok(library.saving(repair.patch.patched.clone())?.0)
            })
    }
}

/// A state the session reached without what the pipeline set up for it.
#[track_caller]
fn lost(what: &str) -> CrampetError {
    CrampetError::new(Code::Internal, format!("The heal session lost its {what}"))
}

impl Work {
    fn driver(&self) -> std::sync::MutexGuard<'_, Option<Arc<dyn LaunchedDriver>>> {
        self.driver.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
