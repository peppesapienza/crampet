//! What `crampet author` prints as an authoring session goes, and what it knows for its prompts:
//! the plan, the question, the recording and the draft, all from the session's events, so it
//! says only what the log says. `AuthoringPrompter` asks the human what the session waits for.

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use crampet_engine::AuthoringReply;
use crampet_engine::session_event::{
    AuthoringState, FlowRecord, FlowText, PlanQuestion, PlanRecord, TraceAction, TraceOutcome,
};
use crampet_engine::session_event::{SessionEntry, SessionEvent};

use crampet_execution::RunResultStatus;
use crampet_flows::FlowDiff;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Keyword};
use crampet_projects::config::AgentRole;

use crate::output::Shown;
use crate::report::{EntrySource, printed};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AuthoringReport {
    pub state: Option<AuthoringState>,
    pub error: Option<CrampetError>,
    pub plan: Option<PlanRecord>,
    /// The Operator's question and the dangerous labels it asks to confirm.
    pub question: Option<(String, Vec<String>)>,
    pub steps: Vec<String>,
    /// The checks those steps made, listed with the final ones at review.
    checks: Vec<String>,
    pub draft: Option<FlowText>,
    /// The draft the Synthesiser pass reviewed, which its version is shown against.
    deterministic: Option<FlowText>,
    pub verification: Option<FlowRecord>,
    pub saved: Option<(FlowId, String)>,
    pub cost_usd: f64,
    /// Whether the session waits for a reply after the last entry: it reached a state that
    /// waits, or the human's plan edit kept it in review.
    pub awaits_reply: bool,
}

impl AuthoringReport {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes in the session's next entry and returns the lines that show it.
    #[expect(clippy::too_many_lines, reason = "one arm per event")]
    pub fn record(&mut self, entry: &SessionEntry) -> Vec<String> {
        self.awaits_reply = false;
        match &entry.event {
            SessionEvent::AuthoringStateChanged { state, error } => {
                self.state = Some(*state);
                self.error.clone_from(error);
                self.awaits_reply = state.awaits_reply();
                self.lines_entering(*state)
            }
            SessionEvent::PlanProposed { plan } | SessionEvent::PlanEdited { plan } => {
                self.plan = Some(plan.clone());
                self.awaits_reply = self.state == Some(AuthoringState::AwaitingPlanReview);
                plan_lines(plan)
            }
            SessionEvent::AgentStarted { role, model } if role == AgentRole::Operator.as_str() => {
                vec![format!("The {role} runs on {model}.")]
            }
            SessionEvent::AgentSaid { text, .. } => text
                .lines()
                .filter(|line| !line.is_empty())
                .map(|line| format!("  › {line}"))
                .collect(),
            SessionEvent::AgentSpent { cost_usd, .. } => {
                self.cost_usd += cost_usd;
                Vec::new()
            }
            SessionEvent::TraceAction { action } => vec![action_line(action)],
            SessionEvent::TraceStepMarked { intent, assertions } => {
                self.steps.push(intent.clone());
                self.checks.extend(assertions.iter().cloned());
                let mut lines = vec![format!("  ✓ {intent}")];
                lines.extend(
                    assertions
                        .iter()
                        .map(|check| format!("      checks: {check}")),
                );
                lines
            }
            SessionEvent::QuestionAsked { question, confirms } => {
                self.question = Some((question.clone(), confirms.clone()));
                vec![String::new(), format!("The Operator asks: {question}")]
            }
            SessionEvent::QuestionAnswered { .. } => {
                self.question = None;
                Vec::new()
            }
            SessionEvent::ExplorationFinished {
                summary,
                assertions,
            } => {
                let mut lines = vec![String::new(), format!("Recording: {summary}")];
                if !self.steps.is_empty() {
                    lines.push("  Steps marked:".to_owned());
                    lines.extend(self.steps.iter().map(|step| format!("    - {step}")));
                }
                let mut checks: Vec<&String> = Vec::new();
                for check in self.checks.iter().chain(assertions) {
                    if !checks.contains(&check) {
                        checks.push(check);
                    }
                }
                if !checks.is_empty() {
                    lines.push("  Proposed checks:".to_owned());
                    lines.extend(checks.iter().map(|check| format!("    - {check}")));
                }
                lines
            }
            SessionEvent::RecordingRejected { .. } => {
                self.steps.clear();
                self.checks.clear();
                Vec::new()
            }
            SessionEvent::DraftReviewed { deterministic } => {
                self.deterministic = Some(deterministic.clone());
                Vec::new()
            }
            SessionEvent::DraftSynthesized { attempt, flow } => {
                self.draft = Some(flow.clone());
                if *attempt != 1 {
                    return vec![format!(
                        "Draft {attempt}, after the last one failed its verification."
                    )];
                }
                self.deterministic
                    .as_ref()
                    .map_or_else(Vec::new, |deterministic| review(flow, deterministic))
            }
            SessionEvent::DraftVerified {
                run, runs, result, ..
            } => {
                self.verification = Some(result.clone());
                let mut lines = vec![verdict(result, *run, *runs)];
                if result.status == RunResultStatus::Passed && run == runs {
                    lines.push(format!(
                        "Golden: the draft passed {runs} {}.",
                        if *runs == 1 { "run" } else { "runs in a row" }
                    ));
                }
                lines
            }
            SessionEvent::FlowSaved { flow_id, path } => {
                self.saved = Some((flow_id.clone(), path.clone()));
                vec![format!("Saved {flow_id} to .crampet/flows/{path}")]
            }
            SessionEvent::Log { level, message } => printed(*level, message),
            SessionEvent::AuthoringStarted { .. }
            | SessionEvent::PlanRevisionRequested { .. }
            | SessionEvent::TraceFinished { .. }
            | SessionEvent::RecordingApproved {}
            | SessionEvent::PlanApproved { .. }
            | SessionEvent::ArtifactCreated { .. }
            | SessionEvent::AgentStarted { .. }
            | SessionEvent::StateChanged { .. }
            | SessionEvent::RunSelected { .. }
            | SessionEvent::RunStarted { .. }
            | SessionEvent::RunFlowStarted { .. }
            | SessionEvent::RunStepStarted { .. }
            | SessionEvent::RunStepResult { .. }
            | SessionEvent::RunFlowFinished { .. }
            | SessionEvent::HealStarted { .. }
            | SessionEvent::HealStateChanged { .. }
            | SessionEvent::HealFlowRun { .. }
            | SessionEvent::HealClassified { .. }
            | SessionEvent::HealReproduced { .. }
            | SessionEvent::HealTriaged { .. }
            | SessionEvent::HealRepaired { .. }
            | SessionEvent::HealVerified { .. }
            | SessionEvent::HealVerificationFailed { .. }
            | SessionEvent::HealUnreachable { .. }
            | SessionEvent::HealNeedsHuman { .. } => Vec::new(),
        }
    }

    fn lines_entering(&self, state: AuthoringState) -> Vec<String> {
        let line = |text: &str| vec![text.to_owned()];
        match state {
            AuthoringState::Planning => line("Planning…"),
            AuthoringState::Preparing => line("Building the app and preparing the simulator…"),
            AuthoringState::Exploring => line("Exploring…"),
            AuthoringState::Synthesizing => line("Writing the flow…"),
            AuthoringState::Verifying => line("Verifying the draft, each run from a clean launch…"),
            AuthoringState::AwaitingSave => {
                let mut lines = vec![String::new(), "The flow:".to_owned(), String::new()];
                if let Some(draft) = &self.draft {
                    lines.extend(draft.text.split('\n').map(|line| format!("  {line}")));
                }
                lines
            }
            AuthoringState::Cancelled => line("Cancelled; nothing was saved."),
            AuthoringState::AwaitingPlanReview
            | AuthoringState::NeedsInput
            | AuthoringState::AwaitingReview
            | AuthoringState::Done
            | AuthoringState::Failed => Vec::new(),
        }
    }

    /// 0 once the flow is saved; 1 when the session failed or ended unsaved. A Ctrl-C's 130 is
    /// the command's.
    pub fn exit_code(&self) -> u8 {
        u8::from(self.state != Some(AuthoringState::Done))
    }

    /// How it ended, for the last line.
    pub fn summary(&self) -> String {
        let cost = if self.cost_usd > 0.0 {
            format!(" The Operator spent ${:.2}.", self.cost_usd)
        } else {
            String::new()
        };
        match self.state {
            Some(AuthoringState::Done) => format!("Done.{cost}"),
            Some(AuthoringState::Failed) => format!("The session failed.{cost}"),
            Some(AuthoringState::Cancelled) => format!("Not saved.{cost}"),
            _ => format!("The session ended early.{cost}"),
        }
    }
}

/// What the Synthesiser pass changed in `deterministic` to make `flow`, as a unified diff.
fn review(flow: &FlowText, deterministic: &FlowText) -> Vec<String> {
    let diff = FlowDiff::of_texts(&deterministic.text, &flow.text, FlowDiff::DEFAULT_CONTEXT);
    if diff.is_empty() {
        return vec!["The Synthesiser pass kept the draft as it was.".to_owned()];
    }
    let mut lines = vec![
        String::new(),
        "The Synthesiser pass changed the draft:".to_owned(),
    ];
    lines.extend(
        diff.unified(&format!("{}.flow.yaml", flow.id))
            .split('\n')
            .filter(|line| !line.is_empty())
            .map(|line| format!("  {line}")),
    );
    lines
}

/// The plan as the human reviews it.
fn plan_lines(plan: &PlanRecord) -> Vec<String> {
    let mut lines = vec![String::new(), "Plan:".to_owned()];
    if !plan.reused_flows.is_empty() {
        let flows: Vec<&str> = plan.reused_flows.iter().map(FlowId::as_str).collect();
        lines.push(format!("  First runs: {}", flows.join(", ")));
    }
    lines.extend(
        plan.intents
            .iter()
            .enumerate()
            .map(|(index, intent)| format!("  {}. {intent}", index + 1)),
    );
    if !plan.vars.is_empty() {
        lines.push(format!("  Variables: {}", plan.vars.join(", ")));
    }
    if !plan.secrets.is_empty() {
        lines.push(format!("  Secrets: {}", plan.secrets.join(", ")));
    }
    for question in &plan.questions {
        lines.push(format!(
            "  Question: {} — {}",
            question.text,
            question.answer.as_deref().unwrap_or("(unanswered)")
        ));
    }
    lines
}

fn unanswered(plan: &PlanRecord) -> Vec<&PlanQuestion> {
    plan.questions
        .iter()
        .filter(|question| question.answer.is_none())
        .collect()
}

/// `    tap #home.next`, `    fill #signIn.email “qa@example.com”`, with a refusal's first line.
fn action_line(action: &TraceAction) -> String {
    let words = [
        Some(action.tool.as_str()),
        action.target.as_deref(),
        action.detail.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    match action.outcome {
        TraceOutcome::Changed => format!("    {words}"),
        TraceOutcome::Unchanged => format!("    {words} (nothing changed)"),
        TraceOutcome::TimedOut => format!("    {words} (timed out)"),
        TraceOutcome::Failed => {
            let reason = action
                .message
                .as_deref()
                .and_then(|message| message.lines().find(|line| !line.is_empty()))
                .unwrap_or_default();
            format!("    {words} — refused: {reason}")
        }
    }
}

/// `  Run 2 of 3 passed (1.2 s).`, or where and why it failed.
fn verdict(result: &FlowRecord, run: i64, runs: i64) -> String {
    let duration = Duration::from_millis(u64::try_from(result.duration_ms).unwrap_or_default());
    match result.status {
        RunResultStatus::Passed | RunResultStatus::Flaky => {
            format!("  Run {run} of {runs} passed ({}).", duration.shown())
        }
        RunResultStatus::Failed | RunResultStatus::Error => {
            let at = result
                .stopped_at
                .as_ref()
                .map_or_else(String::new, |path| format!(" at {path}"));
            let why = result.error.as_ref().map_or_else(
                || {
                    if result.status == RunResultStatus::Failed {
                        "failed".to_owned()
                    } else {
                        "error".to_owned()
                    }
                },
                |error| error.message.clone(),
            );
            format!("  Run {run} of {runs} failed{at}: {why}")
        }
    }
}

/// Where `AuthoringPrompter` reads lines, sends replies and reports: the terminal and `Engine`,
/// or a test's script.
pub trait AuthoringPrompts: Send {
    /// The next line typed after showing `prompt`; `None` at the end of input or once cancelled.
    fn line(&mut self, prompt: &str) -> impl Future<Output = Option<String>> + Send;
    fn reply(
        &mut self,
        reply: AuthoringReply,
    ) -> impl Future<Output = Result<(), CrampetError>> + Send;
    fn say(&mut self, line: &str);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptOutcome {
    Replied,
    /// `q`, a `no` to saving, or the end of input: the session should be cancelled.
    Quit,
}

/// Asks the human what an authoring session waits for, one line at a time, and sends the reply.
/// A reply the session refuses is reported and asked again.
#[derive(Debug)]
pub struct AuthoringPrompter<P> {
    pub prompts: P,
}

impl<P: AuthoringPrompts> AuthoringPrompter<P> {
    pub fn new(prompts: P) -> Self {
        Self { prompts }
    }

    pub async fn ask(&mut self, report: &AuthoringReport) -> PromptOutcome {
        loop {
            let sent = match self.next(report).await {
                Ok(None) => return PromptOutcome::Quit,
                Ok(Some(reply)) => self.prompts.reply(reply).await,
                Err(error) => Err(error),
            };
            match sent {
                Ok(()) => return PromptOutcome::Replied,
                Err(error) => {
                    let hint = error.hint.as_ref().map_or_else(String::new, |hint| {
                        format!(
                            "
hint: {hint}"
                        )
                    });
                    self.prompts.say(&format!("error: {}{hint}", error.message));
                }
            }
        }
    }

    /// The reply to send, or `None` to quit.
    async fn next(
        &mut self,
        report: &AuthoringReport,
    ) -> Result<Option<AuthoringReply>, CrampetError> {
        Ok(match report.state {
            Some(AuthoringState::AwaitingPlanReview) => {
                let Some(plan) = &report.plan else {
                    return Ok(None);
                };
                let open = unanswered(plan);
                if !open.is_empty() {
                    let mut answers = HashMap::new();
                    for question in open {
                        let Some(answer) = self.text(&format!("{} ", question.text)).await else {
                            return Ok(None);
                        };
                        answers.insert(question.text.clone(), answer);
                    }
                    return Ok(Some(AuthoringReply::EditPlan(plan.answering(&answers))));
                }
                self.text("Approve the plan? y approves, or type what to change (q quits): ")
                    .await
                    .map(|answer| {
                        if is_yes(&answer) {
                            AuthoringReply::ApprovePlan
                        } else {
                            AuthoringReply::RevisePlan { feedback: answer }
                        }
                    })
            }
            Some(AuthoringState::NeedsInput) => {
                let Some((_, confirms)) = &report.question else {
                    return Ok(None);
                };
                if confirms.is_empty() {
                    self.text("Your answer (q quits): ")
                        .await
                        .map(AuthoringReply::answer)
                } else {
                    let labels: Vec<String> =
                        confirms.iter().map(|label| format!("“{label}”")).collect();
                    let prompt = format!(
                        "{} is dangerous: y allows it once, or type your answer (q quits): ",
                        labels.join(", ")
                    );
                    self.text(&prompt).await.map(|answer| {
                        if is_yes(&answer) {
                            AuthoringReply::allow_once()
                        } else {
                            AuthoringReply::answer(answer)
                        }
                    })
                }
            }
            Some(AuthoringState::AwaitingReview) => self
                .text(
                    "Approve the recording? y approves, or type what to do differently (q quits): ",
                )
                .await
                .map(|answer| {
                    if is_yes(&answer) {
                        AuthoringReply::ApproveRecording
                    } else {
                        AuthoringReply::RejectRecording { feedback: answer }
                    }
                }),
            Some(AuthoringState::AwaitingSave) => {
                let Some(answer) = self
                    .text("Save it? y saves, n quits without saving: ")
                    .await
                else {
                    return Ok(None);
                };
                if is_yes(&answer) {
                    Some(AuthoringReply::Save)
                } else if is_no(&answer) {
                    None
                } else {
                    return Err(CrampetError::new(Code::InvalidArguments, "Type y or n"));
                }
            }
            _ => None,
        })
    }

    /// A line that isn't empty, asking again for an empty one; `None` for `q` or the end of
    /// input.
    async fn text(&mut self, prompt: &str) -> Option<String> {
        loop {
            let line = self.prompts.line(prompt).await?;
            let text = line.trim();
            if text == "q" || text == "quit" {
                return None;
            }
            if !text.is_empty() {
                return Some(text.to_owned());
            }
        }
    }
}

fn is_yes(text: &str) -> bool {
    matches!(text.to_lowercase().as_str(), "y" | "yes")
}

fn is_no(text: &str) -> bool {
    matches!(text.to_lowercase().as_str(), "n" | "no")
}

/// Prints the session's events to their end and asks at each one it waits on; a quit cancels
/// it. Returns the report and why the stream ended early, if it did.
pub async fn follow<P, C, F>(
    mut entries: impl EntrySource,
    prompter: &mut AuthoringPrompter<P>,
    mut cancel: C,
) -> (AuthoringReport, Option<CrampetError>)
where
    P: AuthoringPrompts,
    C: FnMut() -> F,
    F: Future<Output = ()>,
{
    let mut report = AuthoringReport::new();
    while let Some(entry) = entries.next_entry().await {
        match entry {
            Ok(entry) => {
                for line in report.record(&entry) {
                    println!("{line}");
                }
                if report.awaits_reply && prompter.ask(&report).await == PromptOutcome::Quit {
                    cancel().await;
                }
            }
            Err(error) => return (report, Some(error)),
        }
    }
    (report, None)
}
