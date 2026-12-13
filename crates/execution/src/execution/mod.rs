//! One `Runner::run`: works through the steps, records their results and gathers the evidence of
//! where it stopped. Its steps are in `steps.rs`, finding their elements in `finding.rs` and
//! setting up the app in `app.rs`.

mod app;
mod finding;
mod steps;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::time::SystemTime;

use crampet_device::{AppState, DeviceSession};
use crampet_flows::{Action, Flow, Template};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId};
use tokio::time::Instant;

use crate::matcher::SelectorMatcher;
use crate::result::{
    Divergence, RunEvent, RunResultStatus, StepPath, StepResult, StepStatus, StepWarning,
};
use crate::runner::{Runner, Screenshots};
use crate::variables::Variables;

pub use finding::Missing;

pub(crate) struct FlowExecution<'r> {
    runner: &'r Runner,
    session: &'r DeviceSession,
    events: &'r (dyn Fn(RunEvent) + Send + Sync),
    /// For crash reports: only those written during this run count.
    started_at: SystemTime,
    steps: Vec<StepResult>,
    /// The secrets typed or passed to the app so far, by name, so evidence can be redacted
    /// (boundary 7).
    secrets: HashMap<String, String>,
}

/// Where a run stopped, and why.
#[derive(Debug, Clone)]
pub(crate) struct Stop {
    path: StepPath,
    flow_id: FlowId,
    intent: String,
    error: CrampetError,
}

impl Stop {
    /// `Failed` when the app wasn't as the flow expects; `Error` when the run couldn't go on.
    pub(crate) fn status(&self) -> RunResultStatus {
        if self.path.is_preconditions() || !is_about_the_app(self.error.code) {
            RunResultStatus::Error
        } else {
            RunResultStatus::Failed
        }
    }
}

/// A step's context: what `perform` needs besides the action.
struct StepContext<'c> {
    path: StepPath,
    variables: &'c Variables,
    matcher: &'c SelectorMatcher,
    /// The flows on the way here, outermost first, for catching a flow that calls itself.
    callers: &'c [FlowId],
    timeout: std::time::Duration,
}

type Running<'a> = Pin<Box<dyn Future<Output = Option<Stop>> + Send + 'a>>;

impl<'r> FlowExecution<'r> {
    pub(crate) fn new(
        runner: &'r Runner,
        session: &'r DeviceSession,
        events: &'r (dyn Fn(RunEvent) + Send + Sync),
    ) -> Self {
        Self {
            runner,
            session,
            events,
            started_at: SystemTime::now(),
            steps: Vec::new(),
            secrets: HashMap::new(),
        }
    }

    pub(crate) fn into_steps(self) -> Vec<StepResult> {
        self.steps
    }

    fn app_id(&self) -> &str {
        &self.runner.app.app_id
    }

    /// Runs `flow`, called from the step at `caller` (`PRECONDITIONS` for the top-level flow).
    /// Returns where it stopped, or `None` when every step passed. Boxed: a `runFlow` step runs
    /// its flow through it again.
    pub(crate) fn run<'a>(
        &'a mut self,
        flow: &'a Flow,
        caller: &'a StepPath,
        variables: &'a Variables,
        callers: &'a [FlowId],
    ) -> Running<'a> {
        Box::pin(async move {
            if let Err(error) = self
                .prepare(&flow.preconditions, variables, caller.is_preconditions())
                .await
            {
                return Some(Stop {
                    path: caller.clone(),
                    flow_id: flow.id.clone(),
                    intent: flow.intent.clone(),
                    error,
                });
            }
            let matcher = {
                let variables = variables.clone();
                SelectorMatcher::new(move |variable| variables.value(variable))
            };
            let mut callers = callers.to_vec();
            callers.push(flow.id.clone());
            for step in &flow.steps {
                let path = caller.appending(&step.id);
                (self.events)(RunEvent::StepStarted {
                    path: path.clone(),
                    flow_id: flow.id.clone(),
                    intent: step.intent.clone(),
                });
                tracing::debug!(
                    flow = %flow.id,
                    step = %path,
                    action = ?step.action.kind(),
                    "step started"
                );
                let start = Instant::now();
                let mut warnings = Vec::new();
                let context = StepContext {
                    path: path.clone(),
                    variables,
                    matcher: &matcher,
                    callers: &callers,
                    timeout: step
                        .timeout
                        .unwrap_or(self.runner.configuration.default_timeout),
                };
                match self.perform(&step.action, &context, &mut warnings).await {
                    Ok(Some(stop)) => {
                        let record = Record::new(StepStatus::Failed, start)
                            .error(stop.error.clone())
                            .without_evidence();
                        self.record(&path, flow, record).await;
                        return Some(stop);
                    }
                    Ok(None) => {
                        // A called flow's steps have their own evidence.
                        let calls = matches!(step.action, Action::RunFlow(_));
                        let mut record = Record::new(StepStatus::Passed, start).warnings(warnings);
                        if calls {
                            record = record.without_evidence();
                        }
                        self.record(&path, flow, record).await;
                    }
                    Err(error) => {
                        if step.is_optional && error.code == Code::TargetNotFound {
                            let record = Record::new(StepStatus::Skipped, start)
                                .warnings(warnings)
                                .error(error);
                            self.record(&path, flow, record).await;
                            continue;
                        }
                        let record = Record::new(StepStatus::Failed, start)
                            .warnings(warnings)
                            .error(error.clone());
                        self.record(&path, flow, record).await;
                        return Some(Stop {
                            path,
                            flow_id: flow.id.clone(),
                            intent: step.intent.clone(),
                            error,
                        });
                    }
                }
            }
            None
        })
    }

    /// The evidence of where the run stopped. Best effort: whatever can't be had is `None`.
    pub(crate) async fn divergence(&self, stop: &Stop) -> Divergence {
        let (lifecycle, device) = (&self.runner.lifecycle, &self.runner.device);
        // A separate process from the driver's: it needn't wait for the snapshot.
        let (screenshot, snapshot) = tokio::join!(lifecycle.screenshot(device), async {
            let latest = self.session.latest();
            self.session.observe().await.ok().or(latest)
        });
        let app_state = self.session.app_state().await.ok();
        let crash = if app_state == Some(AppState::NotRunning) {
            lifecycle
                .crash_report(self.app_id(), device, self.started_at)
                .await
                .ok()
                .flatten()
        } else {
            None
        };
        Divergence {
            path: stop.path.clone(),
            flow_id: stop.flow_id.clone(),
            intent: stop.intent.clone(),
            error: stop.error.clone(),
            snapshot: snapshot.map(|s| s.redacting_secrets(&self.secrets)),
            screenshot: screenshot.ok(),
            app_state,
            crash,
        }
    }

    /// `template` with its variables replaced, remembering the secrets it used.
    async fn resolve(
        &mut self,
        template: &Template,
        variables: &Variables,
    ) -> Result<String, CrampetError> {
        let secrets = variables.secrets(template).await?;
        let resolved = variables.resolve(template, &secrets);
        self.secrets.extend(secrets);
        resolved
    }

    async fn record(&mut self, path: &StepPath, flow: &Flow, record: Record) {
        let snapshot = if record.evidence {
            self.session
                .latest()
                .map(|snapshot| snapshot.redacting_secrets(&self.secrets))
        } else {
            None
        };
        let screenshot = if record.evidence
            && record.status != StepStatus::Failed
            && self.runner.configuration.screenshots == Screenshots::EveryStep
        {
            self.runner
                .lifecycle
                .screenshot(&self.runner.device)
                .await
                .ok()
        } else {
            None
        };
        let result = StepResult {
            path: path.clone(),
            flow_id: flow.id.clone(),
            status: record.status,
            duration: record.start.elapsed(),
            warnings: record.warnings,
            error: record.error,
            snapshot,
            screenshot,
        };
        tracing::debug!(
            flow = %flow.id,
            step = %path,
            status = ?record.status,
            elapsed_ms = u64::try_from(result.duration.as_millis()).unwrap_or(u64::MAX),
            "step finished"
        );
        self.steps.push(result.clone());
        (self.events)(RunEvent::StepFinished(Box::new(result)));
    }
}

/// What `record` keeps of a step.
struct Record {
    status: StepStatus,
    start: Instant,
    warnings: Vec<StepWarning>,
    error: Option<CrampetError>,
    evidence: bool,
}

impl Record {
    fn new(status: StepStatus, start: Instant) -> Self {
        Self {
            status,
            start,
            warnings: Vec::new(),
            error: None,
            evidence: true,
        }
    }

    fn warnings(mut self, warnings: Vec<StepWarning>) -> Self {
        self.warnings = warnings;
        self
    }

    fn error(mut self, error: CrampetError) -> Self {
        self.error = Some(error);
        self
    }

    fn without_evidence(mut self) -> Self {
        self.evidence = false;
        self
    }
}

/// The driver refused to act because the screen changed after the element was found
/// (docs/device-layer/interfaces.md §1.1, step 4): finding it again may succeed.
pub(crate) fn is_refusal(code: Code) -> bool {
    matches!(
        code,
        Code::TargetNotFound | Code::TargetAmbiguous | Code::TargetMoved | Code::TargetNotHittable
    )
}

/// Whether it says the app isn't as a step expects, rather than that the run couldn't go on.
fn is_about_the_app(code: Code) -> bool {
    is_refusal(code)
        || matches!(
            code,
            Code::SelectorNotFound
                | Code::AmbiguousSelector
                | Code::AppNotRunning
                | Code::NotFocused
                | Code::KeyboardNotReady
                | Code::AlertNotFound
                | Code::Timeout
                | Code::AssertionFailed
        )
}
