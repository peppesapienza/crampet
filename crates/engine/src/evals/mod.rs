//! Authoring evals (docs/06-agents.md §6): intents run through the real authoring session with a
//! scripted reviewer, and a report to compare across models (D12).

pub mod heal;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::time::{Duration, SystemTime};

use crampet_device::DeviceId;
use crampet_execution::RunResultStatus;
use crampet_primitives::error::Code;
use crampet_primitives::wire::iso8601;
use crampet_primitives::{CrampetError, FlowId};
use crampet_projects::Project;
use crampet_projects::config::AgentRole;
use serde::{Deserialize, Serialize};

use crate::session_event::{AuthoringState, PlanRecord};
use crate::session_event::{SessionEntry, SessionEvent};
use crate::{AuthoringReply, AuthoringRequest, Engine, RunRequest};

/// An eval set's file: the intents, each authored from an empty flow library so the Planner can't
/// reuse the answer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EvalSet {
    pub intents: Vec<EvalIntent>,
}

impl EvalSet {
    /// `INVALID_ARGS` when the JSON doesn't read, an id can't make a flow id (`eval.<id>`, also a
    /// folder name) or two intents share one.
    pub fn from_json(text: &str) -> Result<Self, CrampetError> {
        let set: Self = serde_json::from_str(text).map_err(|error| {
            CrampetError::new(
                Code::InvalidArguments,
                format!("The eval set doesn't read: {error}"),
            )
        })?;
        if let Some(malformed) = set
            .intents
            .iter()
            .find(|intent| !intent.flow_id().is_well_formed())
        {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!(
                    "The eval set's id \"{}\" isn't letters, digits, `-` and `_` in dotted parts",
                    malformed.id
                ),
            ));
        }
        let mut ids = BTreeSet::new();
        if let Some(repeated) = set.intents.iter().find(|intent| !ids.insert(&intent.id)) {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!(
                    "The eval set has two intents with the id \"{}\"",
                    repeated.id
                ),
            ));
        }
        Ok(set)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EvalIntent {
    /// Short and stable, so reports line up across runs; the flow is saved as `eval.<id>`.
    pub id: String,
    pub intent: String,
    #[serde(default)]
    pub launch_arguments: Vec<String>,
}

impl EvalIntent {
    pub fn flow_id(&self) -> FlowId {
        FlowId::new(format!("eval.{}", self.id))
    }
}

/// How an eval runs its intents: the project's environment, the device and the models.
#[derive(Debug, Clone, Default)]
pub struct EvalOptions {
    pub environment: Option<String>,
    pub device: Option<DeviceId>,
    /// Over `crampet.yaml`'s, as `crampet author --model`; empty for the defaults.
    pub models: BTreeMap<AgentRole, String>,
    /// How long one authoring session may take before it's cancelled; 30 minutes by default.
    pub timeout: Option<Duration>,
}

impl Engine {
    /// Authors `intent` in `project`, answering every review as a hurried human would (approve,
    /// "use the defaults", "go ahead"), then runs the saved flow once more from a clean launch.
    /// A session that can't start, fails or runs out of time is a row with its `error`.
    pub async fn evaluate_authoring(
        &self,
        project: &Project,
        intent: &EvalIntent,
        options: &EvalOptions,
    ) -> IntentReport {
        let flow_id = intent.flow_id();
        let started = self
            .start_authoring(
                project,
                AuthoringRequest {
                    environment: options.environment.clone(),
                    device: options.device.clone(),
                    launch_arguments: intent.launch_arguments.clone(),
                    flow_id: Some(flow_id.clone()),
                    models: options.models.clone(),
                    ..AuthoringRequest::new(intent.intent.clone())
                },
            )
            .await;
        let handle = match started {
            Ok(handle) => handle,
            Err(error) => {
                let mut report = IntentReport::from_entries(intent, &[]);
                report.error = Some(error.message);
                return report;
            }
        };
        let mut entries = Vec::new();
        let mut reviewer = HurriedReviewer::default();
        let mut events = self.events(&handle.session, 1).await;
        let followed =
            tokio::time::timeout(options.timeout.unwrap_or(Duration::from_mins(30)), async {
                while let Some(entry) = events.next().await {
                    let entry = entry?;
                    let reply = reviewer.reply(&entry.event);
                    entries.push(entry);
                    if let Some(reply) = reply {
                        self.reply(&handle.session, reply).await?;
                    }
                }
                Ok::<(), CrampetError>(())
            })
            .await;
        let stopped = match followed {
            Err(_) => Some("The session ran out of time".to_owned()),
            Ok(Err(error)) => Some(error.message),
            Ok(Ok(())) => None,
        };
        if stopped.is_some() {
            self.cancel(&handle.session).await;
            // The rest of the log, up to the cancelled state, so state, spend and time are whole.
            while let Some(entry) = events.next().await {
                entries.extend(entry.ok());
            }
        }
        let mut report = IntentReport::from_entries(intent, &entries);
        if report.error.is_none() {
            report.error = stopped;
        }
        if report.saved {
            match self.rerun(project, &flow_id, options).await {
                Ok(status) => report.rerun = Some(status),
                Err(error) => report.rerun_error = Some(error),
            }
        }
        report
    }

    /// The saved flow's status on a run of its own, as `crampet run` would run it.
    async fn rerun(
        &self,
        project: &Project,
        flow: &FlowId,
        options: &EvalOptions,
    ) -> Result<RunResultStatus, String> {
        let run = self
            .start_run(
                project,
                RunRequest {
                    flows: vec![flow.clone()],
                    environment: options.environment.clone(),
                    device: options.device.clone(),
                    ..RunRequest::default()
                },
            )
            .await
            .map_err(|error| error.message)?;
        let mut status = None;
        let mut events = self.events(&run.session, 1).await;
        while let Some(entry) = events.next().await {
            if let Ok(SessionEvent::RunFlowFinished { result }) = entry.map(|entry| entry.event) {
                status = Some(result.status);
            }
        }
        status.ok_or_else(|| "The run ended without the flow's result".to_owned())
    }
}

/// The human's side of an eval: approves every plan, recording and save, answers the plan's open
/// questions with "Use the defaults" and the Operator's with "Go ahead as you think best", and
/// allows once what the Operator asks to confirm.
#[derive(Debug, Default)]
struct HurriedReviewer {
    plan: Option<PlanRecord>,
    confirms: bool,
}

impl HurriedReviewer {
    fn reply(&mut self, event: &SessionEvent) -> Option<AuthoringReply> {
        match event {
            SessionEvent::PlanProposed { plan } => {
                self.plan = Some(plan.clone());
                None
            }
            SessionEvent::QuestionAsked { confirms, .. } => {
                self.confirms = !confirms.is_empty();
                None
            }
            SessionEvent::PlanEdited { plan } => {
                self.plan = Some(plan.clone());
                Some(AuthoringReply::ApprovePlan)
            }
            SessionEvent::AuthoringStateChanged { state, .. } => match state {
                AuthoringState::AwaitingPlanReview => Some(match &self.plan {
                    Some(plan) if plan.questions.iter().any(|q| q.answer.is_none()) => {
                        let answers: HashMap<String, String> = plan
                            .questions
                            .iter()
                            .map(|q| (q.text.clone(), "Use the defaults".to_owned()))
                            .collect();
                        AuthoringReply::EditPlan(plan.answering(&answers))
                    }
                    _ => AuthoringReply::ApprovePlan,
                }),
                AuthoringState::NeedsInput if self.confirms => Some(AuthoringReply::allow_once()),
                AuthoringState::NeedsInput => {
                    Some(AuthoringReply::answer("Go ahead as you think best"))
                }
                AuthoringState::AwaitingReview => Some(AuthoringReply::ApproveRecording),
                AuthoringState::AwaitingSave => Some(AuthoringReply::Save),
                _ => None,
            },
            _ => None,
        }
    }
}

/// How one intent went, read from its authoring session's events.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntentReport {
    pub id: String,
    pub intent: String,
    /// The session's last state: `done` when the flow passed authoring's verification and was
    /// saved.
    pub state: Option<AuthoringState>,
    pub saved: bool,
    /// The saved flow's run of its own after the session; `None` when nothing was saved or the run
    /// gave no result (`rerun_error`).
    pub rerun: Option<RunResultStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rerun_error: Option<String>,
    /// Drafts synthesized: more than one when a draft failed verification.
    pub drafts: i64,
    /// Questions the Operator asked the (scripted) human.
    pub questions: usize,
    /// Every role's `agentSpent` turns and cost, summed; `roles` splits them.
    pub turns: i64,
    #[serde(rename = "costUSD")]
    pub cost_usd: f64,
    pub wall_clock_ms: u64,
    pub roles: BTreeMap<String, RoleSpend>,
    /// Each role's resolved model id (D12).
    pub models: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl IntentReport {
    pub fn from_entries(intent: &EvalIntent, entries: &[SessionEntry]) -> Self {
        let mut report = Self {
            id: intent.id.clone(),
            intent: intent.intent.clone(),
            state: None,
            saved: false,
            rerun: None,
            rerun_error: None,
            drafts: 0,
            questions: 0,
            turns: 0,
            cost_usd: 0.0,
            wall_clock_ms: 0,
            roles: BTreeMap::new(),
            models: BTreeMap::new(),
            error: None,
        };
        for entry in entries {
            match &entry.event {
                SessionEvent::AuthoringStateChanged { state, error } => {
                    report.state = Some(*state);
                    if let Some(error) = error {
                        report.error = Some(error.message.clone());
                    }
                }
                SessionEvent::AgentStarted { role, model } => {
                    report.models.insert(role.clone(), model.clone());
                }
                SessionEvent::AgentSpent {
                    role,
                    turns,
                    cost_usd,
                } => {
                    report.turns += turns;
                    report.cost_usd += cost_usd;
                    report
                        .roles
                        .entry(role.clone())
                        .or_default()
                        .add(*turns, *cost_usd);
                }
                SessionEvent::QuestionAsked { .. } => report.questions += 1,
                SessionEvent::DraftSynthesized { attempt, .. } => {
                    report.drafts = report.drafts.max(*attempt);
                }
                SessionEvent::FlowSaved { .. } => report.saved = true,
                _ => {}
            }
        }
        if let (Some(first), Some(last)) = (entries.first(), entries.last()) {
            report.wall_clock_ms = last.at.duration_since(first.at).map_or(0, |elapsed| {
                u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
            });
        }
        report
    }

    /// Authored, saved, and passing again on a run of its own.
    pub fn verified(&self) -> bool {
        self.state == Some(AuthoringState::Done) && self.rerun == Some(RunResultStatus::Passed)
    }
}

/// What one role spent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleSpend {
    pub turns: i64,
    #[serde(rename = "costUSD")]
    pub cost_usd: f64,
}

impl RoleSpend {
    fn add(&mut self, turns: i64, cost_usd: f64) {
        self.turns += turns;
        self.cost_usd += cost_usd;
    }
}

/// An eval run's report: a row per intent and the totals.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalReport {
    /// 2 counts every role; a report without it is version 1, the Operator's turns and cost only.
    pub schema_version: u32,
    pub started_at: String,
    pub intents: Vec<IntentReport>,
    pub totals: EvalTotals,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalTotals {
    pub intents: usize,
    /// Sessions that ended `done`.
    pub authored: usize,
    pub verified: usize,
    pub turns: i64,
    #[serde(rename = "costUSD")]
    pub cost_usd: f64,
    pub wall_clock_ms: u64,
    pub roles: BTreeMap<String, RoleSpend>,
}

impl EvalReport {
    pub fn new(started: SystemTime, intents: Vec<IntentReport>) -> Self {
        let mut roles: BTreeMap<String, RoleSpend> = BTreeMap::new();
        for (role, spend) in intents.iter().flat_map(|row| &row.roles) {
            roles
                .entry(role.clone())
                .or_default()
                .add(spend.turns, spend.cost_usd);
        }
        let totals = EvalTotals {
            intents: intents.len(),
            authored: intents
                .iter()
                .filter(|row| row.state == Some(AuthoringState::Done))
                .count(),
            verified: intents.iter().filter(|row| row.verified()).count(),
            turns: intents.iter().map(|row| row.turns).sum(),
            cost_usd: intents.iter().map(|row| row.cost_usd).sum(),
            wall_clock_ms: intents.iter().map(|row| row.wall_clock_ms).sum(),
            roles,
        };
        Self {
            schema_version: 2,
            started_at: iso8601::format(started),
            intents,
            totals,
        }
    }

    /// The report as JSON, for comparing runs.
    #[expect(
        clippy::missing_panics_doc,
        reason = "the report has only strings and numbers"
    )]
    pub fn json(&self) -> String {
        serde_json::to_string_pretty(self).expect("the report has only strings and numbers")
    }

    /// The report as a Markdown table, for a PR or an issue.
    pub fn table(&self) -> String {
        let mut table = String::from(
            "| Intent | Authored | Verified | Drafts | Questions | Turns | Cost | Time | Models |\n\
             |---|---|---|---|---|---|---|---|---|\n",
        );
        for row in &self.intents {
            let authored = match (row.state, &row.error) {
                (Some(AuthoringState::Done), _) => "yes".to_owned(),
                (_, Some(error)) => format!("no: {}", cell(error)),
                (Some(state), None) => format!("no: {state:?}"),
                (None, None) => "no".to_owned(),
            };
            let verified = match (row.verified(), &row.rerun_error) {
                (true, _) => "yes".to_owned(),
                (false, Some(error)) => format!("no: {}", cell(error)),
                (false, None) => "no".to_owned(),
            };
            let models: BTreeSet<&str> = row.models.values().map(String::as_str).collect();
            let _ = writeln!(
                table,
                "| {} | {authored} | {verified} | {} | {} | {} | ${:.2} | {} | {} |",
                row.id,
                row.drafts,
                row.questions,
                row.turns,
                row.cost_usd,
                minutes(row.wall_clock_ms),
                models.into_iter().collect::<Vec<_>>().join(", "),
            );
        }
        let totals = &self.totals;
        let _ = writeln!(
            table,
            "| **Total** | {}/{} | {}/{} | | | {} | ${:.2} | {} | |",
            totals.authored,
            totals.intents,
            totals.verified,
            totals.intents,
            totals.turns,
            totals.cost_usd,
            minutes(totals.wall_clock_ms),
        );
        if !totals.roles.is_empty() {
            let roles: Vec<String> = totals
                .roles
                .iter()
                .map(|(role, spend)| {
                    let turns = if spend.turns == 1 { "turn" } else { "turns" };
                    format!("{role} {} {turns} ${:.2}", spend.turns, spend.cost_usd)
                })
                .collect();
            let _ = writeln!(table, "\nBy role: {}.", roles.join(", "));
        }
        table
    }
}

/// An error as a table cell: one line, no pipes, its first 100 characters; the JSON has it whole.
pub(crate) fn cell(text: &str) -> String {
    const LONGEST: usize = 100;
    let line = text.lines().next().unwrap_or_default().replace('|', "/");
    if line.chars().count() > LONGEST {
        format!("{}…", line.chars().take(LONGEST).collect::<String>())
    } else {
        line
    }
}

pub(crate) fn minutes(ms: u64) -> String {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a wall-clock in minutes, to one decimal"
    )]
    let minutes = ms as f64 / 60_000.0;
    format!("{minutes:.1} min")
}

#[cfg(test)]
mod tests;
