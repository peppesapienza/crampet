//! An authoring session's work, once `start_authoring` has checked its
//! inputs (docs/03-domain-model.md, Authoring session). It acts in each state the session is in
//! and feeds the result to `AuthoringControl`, and waits in the states that wait for the human.
//!
//! - `planning`: the Planner, with the project's flows and the environment's names.
//! - `preparing`: the build and the device as a run's, then the app's clean launch and the plan's
//!   reused flows with `Runner`, then one tool session for the Operator.
//! - `exploring`: one Operator turn; its trace is logged as it's recorded and kept in
//!   `trace.json`.
//! - `synthesizing`: the `Synthesizer`'s draft, polished by the Synthesiser pass.
//! - `verifying`: `defaults.verificationRuns` runs of the draft in a row, each from a clean
//!   launch, up to the first that fails.
//!
//! The driver and the tool server are stopped at the end, whatever happens.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use crampet_agent_tools::{
    AgentToolServer, DangerousLabels, DeviceTools, DeviceToolsOptions, LifecycleRelauncher, Limit,
    SecretScope, ToolBudget, TraceRecorder, TurnEnd,
};
use crampet_agents::claude_code::{ClaudeCodeEvent, ClaudeModel, Content, McpServer};
use crampet_agents::roles::{OperatorHost, Spend};
use crampet_agents::{
    AgentBackend, AgentRole, EventHandler, OperatorAgent, PlannerAgent, SynthesisReviewerAgent,
};
use crampet_authoring::session::{Input, State};
use crampet_authoring::synthesizer::Header;
use crampet_authoring::{
    ExplorationOutcome, ExplorationReport, ExplorationTurn, Explorer, Plan, PlanRequest, Planner,
    ReviewRequest, SynthesisReviewer, Synthesizer,
};
use crampet_device::trace::InteractionTrace;
use crampet_device::{DeviceSession, DeviceSpec, LaunchedDriver};
use crampet_execution::{AppUnderTest, Runner, Variables};
use crampet_flows::{Action, Flow, FlowLibrary, Preconditions, RunFlow, Step};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Platform, SecretRedaction, SessionId};
use crampet_projects::config::{AgentRole as ConfigRole, Budget};
use crampet_projects::{Project, SecretProvider};

use crate::Engine;
use crate::authoring_control::AuthoringControl;
use crate::authoring_request::AuthoringRequest;
use crate::contexts::runner_configuration;
use crate::device_preparation::Preparation;
use crate::live_session::LiveSession;
use crate::session_event::{FlowRecord, FlowText, LogLevel, SessionEvent};

pub(crate) struct AuthoringPipeline {
    pub(crate) control: Arc<AuthoringControl>,
    pub(crate) project: Project,
    pub(crate) request: AuthoringRequest,
    pub(crate) library: FlowLibrary,
    pub(crate) header: Header,
    pub(crate) device: DeviceSpec,
    pub(crate) app_id: String,
    pub(crate) platform: Platform,
    pub(crate) engine: Engine,
    pub(crate) backend: Arc<dyn AgentBackend>,
    /// Where the agents' working directories go.
    pub(crate) scratch: PathBuf,
    /// The environment's `${vars}` and the names of its variables and secrets.
    pub(crate) values: BTreeMap<String, String>,
    pub(crate) names: (Vec<String>, Vec<String>),
    pub(crate) secrets: Arc<dyn SecretProvider>,
    pub(crate) variables: Variables,
    /// The environment's secrets, which the driver's log hides as the session's events do (D43).
    pub(crate) redaction: SecretRedaction,
}

/// What the cleanup stops, once it's started.
#[derive(Default)]
struct Held {
    driver: Option<Arc<dyn LaunchedDriver>>,
    tools: Option<Arc<AgentToolServer>>,
    trace: Option<Arc<TraceLog>>,
}

impl AuthoringPipeline {
    fn session(&self) -> &Arc<LiveSession> {
        &self.control.log
    }

    /// Runs the session to its end, whatever happens; `LiveSession::request_cancel` ends it
    /// `cancelled`.
    pub(crate) async fn execute(self) {
        let started = std::time::Instant::now();
        let held = Mutex::new(Held::default());
        let mut cancelled = self.session().cancelled();
        // Dropping the work's future on a cancel stops whatever it awaits; cleanup comes after.
        let failure = tokio::select! {
            biased;
            _ = cancelled.wait_for(|cancelled| *cancelled) => None,
            result = self.drive(&held) => result.err(),
        };
        let held = held.into_inner().unwrap_or_else(PoisonError::into_inner);
        // The driver gets its shutdown request and grace period, and the end is still logged.
        self.session().device_stopped();
        if let Some(driver) = &held.driver {
            driver.stop().await;
        }
        // One a cancelled preparation had taken or started.
        self.engine.kept_drivers().stopped().await;
        if let Some(tools) = &held.tools {
            tools.stop().await;
        }
        let ending = async {
            if let Some(trace) = &held.trace {
                trace.save().await?;
            }
            self.control.end(failure).await
        }
        .await
        .err();
        tracing::info!(
            session = %self.session().id,
            state = ?self.control.session().state(),
            elapsed_ms = crate::elapsed_ms(started),
            "authoring ended"
        );
        self.engine.drop_authoring(self.session(), ending.is_none());
        self.session().end(ending.as_ref());
    }

    /// Fails only when the control can't take what happened (the log can't be written); every
    /// other error fails the session and ends the loop.
    async fn drive(&self, held: &Mutex<Held>) -> Result<(), CrampetError> {
        let mut exploration: Option<Exploration> = None;
        let mut synthesis = Synthesis::default();
        loop {
            let current = self.control.session();
            if current.state().is_terminal() {
                return Ok(());
            }
            let step = async {
                match current.state() {
                    State::Planning => {
                        let request = PlanRequest {
                            intent: current.intent().to_owned(),
                            flows: self.library.summaries(),
                            vars: self.names.0.clone(),
                            secrets: self.names.1.clone(),
                            revision: self.control.take_revision(),
                        };
                        let plan = self.planner().plan(request).await?;
                        self.control.apply(Input::Planned(plan))
                    }
                    State::AwaitingPlanReview
                    | State::NeedsInput
                    | State::AwaitingReview
                    | State::AwaitingSave => {
                        // A wake-up with the state unchanged just waits again.
                        self.control.wait_for_reply().await;
                        Ok(())
                    }
                    State::Preparing => {
                        let plan = current.plan().cloned().ok_or_else(|| lost("plan"))?;
                        let prepared = self.prepare(&plan, held).await?;
                        held.lock().unwrap_or_else(PoisonError::into_inner).trace =
                            Some(Arc::clone(&prepared.trace));
                        self.control
                            .exploring(prepared.tools.dangerous_labels().clone(), plan);
                        exploration = Some(prepared);
                        self.control.apply(Input::Prepared)
                    }
                    State::Exploring => {
                        let exploration = exploration.as_ref().ok_or_else(|| lost("device"))?;
                        let turn = self
                            .control
                            .take_turn()
                            .ok_or_else(|| lost("Operator's next turn"))?;
                        if let (ExplorationTurn::Feedback(_), Some(plan)) = (&turn, current.plan())
                        {
                            // A rejected recording starts over where the reused flows leave the
                            // app, so the draft is the new walk only, not the rejected one with
                            // the agent's corrections after it.
                            self.launch(plan, exploration).await?;
                            exploration.trace.restart().await;
                        }
                        match exploration.explore(turn, current.id()).await? {
                            ExplorationOutcome::Asked { question } => self.control.asked(question),
                            ExplorationOutcome::Finished(report) => {
                                self.control.apply(Input::Explored(report))
                            }
                        }
                    }
                    State::Synthesizing => {
                        let (Some(exploration), Some(plan), Some(report)) =
                            (exploration.as_ref(), current.plan(), current.report())
                        else {
                            return Err(lost("recording"));
                        };
                        let trace = exploration.trace.recorder.trace();
                        let draft = synthesis
                            .next(current.synthesis_attempts(), plan, report, &trace, self)
                            .await?;
                        self.control.apply(draft)
                    }
                    State::Verifying => {
                        let (Some(exploration), Some(draft)) =
                            (exploration.as_ref(), current.draft())
                        else {
                            return Err(lost("draft"));
                        };
                        let verified = self
                            .verify(draft, current.synthesis_attempts(), exploration)
                            .await?;
                        if let Input::VerificationFailed(error) = &verified {
                            synthesis.failure = Some(error.clone());
                        }
                        self.control.apply(verified)
                    }
                    State::Done | State::Failed | State::Cancelled => Ok(()),
                }
            };
            // An agent, the device or the log: the session fails with it, and `end` has nothing
            // to do.
            if let Err(error) = step.await {
                self.control.apply(Input::Fail(error))?;
            }
        }
    }

    fn planner(&self) -> PlannerAgent {
        let mut planner = PlannerAgent::new(Arc::clone(&self.backend), &self.scratch);
        planner.model = self.model(ConfigRole::Planner, AgentRole::Planner);
        planner.on_event = self.single_call_log(AgentRole::Planner, planner.model.clone());
        planner
    }

    /// Logs a single-call role's model and spend. No `ToolBudget` counts it: only the
    /// Operator's turns have one (D38).
    fn single_call_log(&self, role: AgentRole, requested: ClaudeModel) -> EventHandler {
        let session = Arc::clone(self.session());
        Arc::new(move |event| {
            match event {
                ClaudeCodeEvent::Started(info) => {
                    log_started(&session, role, info.model.as_ref().unwrap_or(&requested));
                }
                ClaudeCodeEvent::Finished(result) => {
                    log_spent(&session, role, result.turns, result.cost_usd);
                }
                _ => {}
            }
            Box::pin(async {})
        })
    }

    /// The role's model: `--model`, then `agents.<role>.model`, then its default (D12).
    fn model(&self, role: ConfigRole, agent: AgentRole) -> ClaudeModel {
        let model = self
            .request
            .models
            .get(&role)
            .cloned()
            .or_else(|| self.project.config.agents().get(role).model);
        let model = model.map_or_else(|| agent.default_model(), ClaudeModel::new);
        tracing::debug!(role = ?role, model = %model, "agent model chosen");
        model
    }

    /// The device, the app where the plan's reused flows leave it, and the Operator on one tool
    /// session over it.
    #[expect(clippy::too_many_lines, reason = "one step after another, in order")]
    async fn prepare(&self, plan: &Plan, held: &Mutex<Held>) -> Result<Exploration, CrampetError> {
        if let Some(name) = plan
            .vars
            .iter()
            .find(|name| !self.values.contains_key(*name))
        {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("${{vars.{name}}} has no value"),
            )
            .with_hint(format!(
                "Set it in .crampet/env/{}.env or as an env var",
                self.request.environment.as_deref().unwrap_or("<env>")
            )));
        }
        let session = self.session();
        let driver_log = session.folder.artifacts().join("driver.log");
        let prepared = self
            .engine
            .prepare_device(
                Preparation {
                    project: &self.project,
                    platform: self.platform,
                    spec: &self.device,
                    driver_log: &driver_log,
                    redaction: &self.redaction,
                    keeper: None,
                    background: None,
                    clears_state_of: None,
                },
                || Ok(()),
                || Ok(()),
                |driver| {
                    held.lock().unwrap_or_else(PoisonError::into_inner).driver =
                        Some(Arc::clone(driver));
                },
            )
            .await?;
        let driver = Arc::clone(&prepared.driver.running);
        session.device_up(driver.ui());
        session.record(&SessionEvent::ArtifactCreated {
            path: "driver.log".to_owned(),
        })?;

        let id = prepared.info.id.clone();
        let lifecycle = Arc::clone(&self.engine.adapters().on(self.platform)?.devices);
        let runner = Runner::new(
            AppUnderTest {
                app_id: self.app_id.clone(),
                build: prepared.build.artifact.clone(),
                is_newly_installed: false,
            },
            id.clone(),
            Arc::clone(&lifecycle),
            Arc::new(self.library.clone()),
            runner_configuration(&self.project.config),
        );
        let device = Arc::new(DeviceSession::new(self.app_id.clone(), driver.ui()));
        let relauncher = Arc::new(LifecycleRelauncher::new(
            lifecycle,
            id,
            self.app_id.clone(),
            prepared.build.artifact.clone(),
            self.request.launch_arguments.clone(),
            HashMap::new(),
        ));
        let mut exploration = Exploration {
            agent: None,
            tools: DeviceTools::new(Arc::clone(&device)),
            budget: Arc::new(ToolBudget::new(Budget::AUTHORING)),
            trace: Arc::new(TraceLog::new(
                Arc::new(TraceRecorder::new(SecretScope::default())),
                Arc::clone(session),
                None,
            )),
            runner,
            relauncher: Arc::clone(&relauncher),
            device: Arc::clone(&device),
        };
        self.launch(plan, &exploration).await?;

        let mut known = HashMap::new();
        for name in &plan.secrets {
            known.insert(name.clone(), self.secrets.secret(name).await?);
        }
        let scope = SecretScope::new(known);
        let recorder = Arc::new(TraceRecorder::new(scope.clone()));
        let tools = DeviceTools::with_options(
            Arc::clone(&device),
            DeviceToolsOptions {
                relauncher: Some(relauncher),
                secrets: Some(Arc::clone(&self.secrets)),
                scope: scope.clone(),
                recorder: Some(Arc::clone(&recorder)),
                dangerous_labels: DangerousLabels::new(&self.project.config.dangerous_labels),
            },
        );
        let budget = Arc::new(ToolBudget::new(
            self.project
                .config
                .agents()
                .get(ConfigRole::Operator)
                .budget
                .unwrap_or(Budget::AUTHORING),
        ));
        let server = Arc::new(AgentToolServer::default());
        held.lock().unwrap_or_else(PoisonError::into_inner).tools = Some(Arc::clone(&server));
        let endpoint = server
            .open_session(tools.tools()?, scope, Some(Arc::clone(&budget)))
            .await?;
        let screens = tools.clone();
        let trace = Arc::new(TraceLog::new(
            recorder,
            Arc::clone(session),
            // Half the screen's pixels, as the mirror's focus view: one capture, ~100 ms (spike
            // #134); the secret check reads the action's own snapshot.
            Some(Arc::new(move |entry| {
                let screens = screens.clone();
                Box::pin(async move {
                    screens
                        .screenshot_after_entry(0.5, entry)
                        .await
                        .map(|frame| frame.jpeg)
                })
            })),
        ));
        let model = self.model(ConfigRole::Operator, AgentRole::Operator);
        let host = Arc::new(Host {
            tools: tools.clone(),
            budget: Arc::clone(&budget),
            session: Arc::clone(session),
            model: model.clone(),
            trace: Arc::clone(&trace),
        });
        let mut agent = OperatorAgent::new(
            Arc::clone(&self.backend),
            McpServer::new(endpoint.url.clone(), endpoint.token),
            &self.scratch,
            host,
        );
        agent.model = model;
        // Past the tool layer's limits, so the agent has room to call `finish` (D38).
        agent.max_budget_usd = Some(budget.budget.max_usd * 1.2);
        agent.max_turns = Some(budget.budget.max_turns + 10);
        agent.variables = self
            .values
            .iter()
            .filter(|(name, _)| plan.vars.contains(name))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        exploration.agent = Some(Arc::new(agent));
        exploration.tools = tools;
        exploration.budget = budget;
        exploration.trace = trace;
        Ok(exploration)
    }

    /// Launches the app from a clean install, then runs the plan's reused flows, as the draft's
    /// preconditions and first steps will.
    async fn launch(&self, plan: &Plan, exploration: &Exploration) -> Result<(), CrampetError> {
        if plan.reused_flows.is_empty() {
            let clear_state = self
                .header
                .launch
                .as_ref()
                .is_none_or(|launch| launch.clear_state);
            crampet_agent_tools::AppRelauncher::relaunch(
                exploration.relauncher.as_ref(),
                clear_state,
            )
            .await?;
            // A launch returns before the driver sees the app.
            return exploration
                .device
                .wait_until_foreground(Duration::from_secs(15))
                .await;
        }
        let steps = plan
            .reused_flows
            .iter()
            .enumerate()
            .map(|(number, reference)| {
                Step::new(
                    format!("s{}", number + 1).as_str(),
                    &format!("Run {reference}"),
                    Action::RunFlow(RunFlow::new(reference.clone(), BTreeMap::new())?),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let flow = Flow::with(
            self.header.id.clone(),
            self.header.name.clone(),
            self.header.intent.clone(),
            Vec::new(),
            Vec::new(),
            Preconditions {
                launch_app: self.header.launch.clone(),
                ..Preconditions::default()
            },
            steps,
        )?;
        let result = exploration
            .runner
            .run(&flow, &exploration.device, &self.variables, &|_| {})
            .await;
        if let Some(divergence) = &result.divergence {
            let error = &divergence.error;
            return Err(CrampetError::new(
                error.code,
                format!("The reused flows didn't pass: {}", error.message),
            )
            .with_hint("Run them with `crampet run`, or plan without them"));
        }
        Ok(())
    }

    /// The Synthesiser pass's version of `draft`; `draft` itself when the pass fails, with a
    /// warning: the deterministic draft is a flow already (docs/06-agents.md §1).
    async fn review(&self, draft: &Flow, plan: &Plan, report: &ExplorationReport) -> Flow {
        let mut reviewer = SynthesisReviewerAgent::new(Arc::clone(&self.backend), &self.scratch);
        reviewer.model = self.model(ConfigRole::Synthesizer, AgentRole::Synthesizer);
        reviewer.on_event = self.single_call_log(AgentRole::Synthesizer, reviewer.model.clone());
        let request = ReviewRequest {
            draft: draft.clone(),
            plan: plan.clone(),
            report: report.clone(),
        };
        // A log that can't be written fails the session at its next state change.
        match reviewer.review(request).await {
            Ok(patch) => {
                // What the human reviews the pass's changes against.
                let _ = self.session().record(&SessionEvent::DraftReviewed {
                    deterministic: FlowText::from(draft),
                });
                patch.reviewed
            }
            Err(error) => {
                let _ = self.session().record(&SessionEvent::Log {
                    level: LogLevel::Warning,
                    message: format!(
                        "The Synthesiser pass failed, so the draft is the deterministic one: {}",
                        error.message
                    ),
                });
                draft.clone()
            }
        }
    }

    /// Runs `draft` `defaults.verificationRuns` times in a row, each from a clean launch (its
    /// `launchApp`), and logs each run: golden takes them all passing (docs/02-architecture.md,
    /// Determinism). The first failure is the verification's, so the runs after it don't run.
    async fn verify(
        &self,
        draft: &Flow,
        attempt: usize,
        exploration: &Exploration,
    ) -> Result<Input, CrampetError> {
        let runs = self.project.config.defaults.verification_runs;
        for run in 1..=runs {
            let result = exploration
                .runner
                .run(draft, &exploration.device, &self.variables, &|_| {})
                .await;
            self.session().record_evidence(&result, 1)?;
            self.session().record(&SessionEvent::DraftVerified {
                attempt: i64::try_from(attempt).unwrap_or(i64::MAX),
                run,
                runs,
                result: FlowRecord::from(&result),
            })?;
            if let Some(divergence) = &result.divergence {
                let error = &divergence.error;
                let mut failed = CrampetError::new(
                    error.code,
                    format!("Run {run} of {runs} failed: {}", error.message),
                );
                failed.hint.clone_from(&error.hint);
                return Ok(Input::VerificationFailed(failed));
            }
        }
        Ok(Input::Verified)
    }
}

/// Which draft each attempt verifies: the Synthesiser pass's first, then, if it failed and the
/// pass changed it, the deterministic one. The trace doesn't change between attempts, so there's
/// nothing else to try.
#[derive(Default)]
struct Synthesis {
    reviewed: bool,
    failure: Option<CrampetError>,
}

impl Synthesis {
    async fn next(
        &mut self,
        attempts: usize,
        plan: &Plan,
        report: &ExplorationReport,
        trace: &InteractionTrace,
        pipeline: &AuthoringPipeline,
    ) -> Result<Input, CrampetError> {
        let variables: HashMap<String, String> = pipeline
            .values
            .iter()
            .filter(|(name, _)| plan.vars.contains(name))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let draft = Synthesizer {
            default_timeout: pipeline.project.config.defaults.timeout,
        }
        .draft_reporting(&pipeline.header, plan, trace, &variables)?;
        let (draft, uncovered) = (draft.flow, draft.uncovered);
        if attempts == 0 {
            // A warning, so the CLI prints it and the app's feed shows it; saving isn't blocked.
            for step in &uncovered {
                let _ = pipeline.session().record(&SessionEvent::Log {
                    level: LogLevel::Warning,
                    message: format!(
                        "The recording left nothing for the step “{step}”: check that the flow \
                         covers it"
                    ),
                });
            }
            let polished = pipeline.review(&draft, plan, report).await;
            self.reviewed = polished != draft;
            return Ok(Input::Synthesized(Box::new(polished)));
        }
        if self.reviewed {
            self.reviewed = false;
            return Ok(Input::Synthesized(Box::new(draft)));
        }
        Ok(Input::Fail(self.failure.clone().unwrap_or_else(|| {
            CrampetError::new(Code::Internal, "The draft failed its verification")
        })))
    }
}

/// One session's Operator, on its tools and device.
struct Exploration {
    /// `None` only while the app is launched for the first time.
    agent: Option<Arc<OperatorAgent>>,
    tools: DeviceTools,
    budget: Arc<ToolBudget>,
    trace: Arc<TraceLog>,
    runner: Runner,
    relauncher: Arc<LifecycleRelauncher>,
    device: Arc<DeviceSession>,
}

impl Exploration {
    /// One Operator turn, with the human's words in the trace first; the trace is logged and
    /// written once the turn has ended.
    async fn explore(
        &self,
        turn: ExplorationTurn,
        session: &SessionId,
    ) -> Result<ExplorationOutcome, CrampetError> {
        let agent = self.agent.as_ref().ok_or_else(|| lost("Operator"))?;
        self.tools.begin_turn();
        match &turn {
            ExplorationTurn::Start(_) => {}
            ExplorationTurn::Answer(text) | ExplorationTurn::Feedback(text) => {
                self.trace.recorder.record_user(text);
            }
        }
        let outcome = agent.explore(turn, session).await?;
        self.trace.save().await?;
        if let (ExplorationOutcome::Asked { .. }, Some(limit)) = (&outcome, self.budget.exceeded())
        {
            // `Limit`'s raw value in the Swift build.
            let limit = match limit {
                Limit::Turns => "turns",
                Limit::Dollars => "dollars",
                Limit::Time => "time",
            };
            return Err(CrampetError::new(
                Code::BudgetExceeded,
                format!("The authoring session's budget ({limit}) is spent"),
            )
            .with_hint(
                "Raise agents.operator.budget in crampet.yaml, or author a shorter journey",
            ));
        }
        Ok(outcome)
    }
}

/// What only Engine sees of the Operator's turns: how each ended, what it spent, and its events.
struct Host {
    tools: DeviceTools,
    budget: Arc<ToolBudget>,
    session: Arc<LiveSession>,
    model: ClaudeModel,
    trace: Arc<TraceLog>,
}

#[async_trait]
impl OperatorHost for Host {
    async fn outcome(
        &self,
        _session: &SessionId,
    ) -> Result<Option<ExplorationOutcome>, CrampetError> {
        Ok(self.tools.take_turn_end().and_then(|end| match end {
            TurnEnd::Finished {
                summary,
                assertions,
            } => Some(ExplorationOutcome::Finished(ExplorationReport::new(
                summary, assertions,
            ))),
            TurnEnd::Asked { question } => Some(ExplorationOutcome::Asked { question }),
            // A Healer's ends; authoring's tools have neither.
            TurnEnd::Proposed { .. } | TurnEnd::Unreachable { .. } => None,
        }))
    }

    async fn spent(&self, _session: &SessionId, spend: Spend) {
        self.budget.add(spend.turns, spend.usd);
        log_spent(&self.session, AgentRole::Operator, spend.turns, spend.usd);
    }

    /// Logs what the Operator's `claude` says: the model it started on (D12), its words, and the
    /// trace's new entries after each tool call.
    async fn event(&self, _session: &SessionId, event: ClaudeCodeEvent) {
        // Narration: a log that can't be written fails the session at its next state change.
        match event {
            ClaudeCodeEvent::Started(info) => {
                let model = info.model.as_ref().unwrap_or(&self.model);
                log_started(&self.session, AgentRole::Operator, model);
            }
            ClaudeCodeEvent::Assistant(contents) => {
                for content in contents {
                    if let Content::Text(text) = content
                        && !text.trim().is_empty()
                    {
                        let _ = self.session.record(&SessionEvent::AgentSaid {
                            role: "operator".to_owned(),
                            text,
                        });
                    }
                }
            }
            ClaudeCodeEvent::ToolResults(_) => {
                let _ = self.trace.log().await;
            }
            ClaudeCodeEvent::Retrying { .. }
            | ClaudeCodeEvent::Finished(_)
            | ClaudeCodeEvent::Other(_) => {}
        }
    }
}

// Narration: a log that can't be written fails the session at its next state change.
fn log_started(session: &LiveSession, role: AgentRole, model: &ClaudeModel) {
    let _ = session.record(&SessionEvent::AgentStarted {
        role: role.as_str().to_owned(),
        model: model.as_str().to_owned(),
    });
}

fn log_spent(session: &LiveSession, role: AgentRole, turns: i64, cost_usd: f64) {
    let _ = session.record(&SessionEvent::AgentSpent {
        role: role.as_str().to_owned(),
        turns,
        cost_usd,
    });
}

/// A JPEG of the screen the action at an entry left; `None` when there's none to keep (a later
/// call moved the device on, a secret is on screen).
type Screen = Arc<
    dyn Fn(usize) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<Vec<u8>>> + Send>>
        + Send
        + Sync,
>;

/// Logs a trace's entries as they're recorded, once each and in order, and writes `trace.json`.
/// The Operator's events log after each tool call; the pipeline saves after each turn. After
/// logging actions it keeps a picture of the screen the last one left in `artifacts/walk~screens/`,
/// for the human's review of the walk, unless the device has moved on since.
///
/// The only way to the recorder's restart, so restarting it always resets `logged` with it.
struct TraceLog {
    recorder: Arc<TraceRecorder>,
    session: Arc<LiveSession>,
    screen: Option<Screen>,
    /// One flush at a time: two would log entries twice.
    state: tokio::sync::Mutex<Logged>,
}

#[derive(Default)]
struct Logged {
    entries: usize,
    /// Not reset by a restart: a rejected walk's pictures stay with its entries in the log.
    screens: usize,
}

impl TraceLog {
    fn new(
        recorder: Arc<TraceRecorder>,
        session: Arc<LiveSession>,
        screen: Option<Screen>,
    ) -> Self {
        Self {
            recorder,
            session,
            screen,
            state: tokio::sync::Mutex::new(Logged::default()),
        }
    }

    /// Logs what's new.
    async fn log(&self) -> Result<(), CrampetError> {
        self.flush(false).await
    }

    /// Logs what's new and writes `trace.json`, which costs the whole trace: once a turn, not
    /// once a tool call.
    async fn save(&self) -> Result<(), CrampetError> {
        self.flush(true).await
    }

    async fn flush(&self, writing: bool) -> Result<(), CrampetError> {
        let mut logged = self.state.lock().await;
        let trace = self.recorder.trace();
        let entries = trace.entries();
        // The screen now is the one the last new action left.
        let last_action = (logged.entries..entries.len())
            .rev()
            .find(|&index| matches!(entries[index], crampet_device::trace::Entry::Action(_)));
        while logged.entries < entries.len() {
            let index = logged.entries;
            // Counted before it's written: a log that can't be written fails the session anyway.
            logged.entries += 1;
            if let Some(event) = SessionEvent::trace(&entries[index]) {
                self.session.record(&event)?;
            }
            if Some(index) == last_action {
                self.keep_screen(index, &mut logged).await?;
            }
        }
        if writing {
            self.session.folder.write_trace(&trace)?;
        }
        Ok(())
    }

    /// The screen the action at `entry` left, as `walk~screens/<NNN>.jpg`.
    async fn keep_screen(&self, entry: usize, logged: &mut Logged) -> Result<(), CrampetError> {
        let Some(screen) = &self.screen else {
            return Ok(());
        };
        let Some(jpeg) = screen(entry).await else {
            return Ok(());
        };
        logged.screens += 1;
        let path = SessionEvent::walk_screen(u32::try_from(logged.screens).unwrap_or(u32::MAX));
        self.session.folder.write_artifact(&jpeg, &path)?;
        self.session
            .record(&SessionEvent::ArtifactCreated { path })?;
        Ok(())
    }

    /// Starts the trace over for a new recording; the log keeps the rejected one's entries.
    async fn restart(&self) {
        let mut logged = self.state.lock().await;
        self.recorder.restart();
        logged.entries = 0;
    }
}

/// A state the session reached without what the pipeline set up for it.
#[track_caller]
fn lost(what: &str) -> CrampetError {
    CrampetError::new(
        Code::Internal,
        format!("The authoring session lost its {what}"),
    )
}

impl Engine {
    /// `drop_session`, for an authoring session: `reply` no longer reaches it either.
    pub(crate) fn drop_authoring(&self, session: &LiveSession, ended: bool) {
        self.authoring().remove(&session.id);
        self.drop_session(session, ended);
    }
}

#[cfg(test)]
mod tests;
