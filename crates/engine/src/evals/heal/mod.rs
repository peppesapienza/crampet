//! The healing evals (docs/07-healing.md, Evals): how one heal of a fixture variant went, judged
//! by rules, and the report over many. Which variant is which, and the patch each one expects,
//! are the harness's (`tests/e2e/heal_evals.rs`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::SystemTime;

use crampet_primitives::error::Code;
use crampet_primitives::wire::iso8601;
use serde::Serialize;

use super::{cell, minutes};
use crate::session_event::{HealClass, HealState, SessionEvent};

/// What the right outcome of a variant is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Expected {
    /// A drift: a verified proposal with the expected change.
    Repair,
    /// A bug an agent has to recognise: no proposal.
    NoProposal,
    /// A crash: a suspected regression, decided with no agent.
    Crash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    /// A drift repaired as expected.
    Right,
    /// A drift with a proposal that isn't the expected change.
    Wrong,
    /// A drift with no proposal.
    NotRepaired,
    /// A drift the flow passes as it is: nothing to repair.
    PassedUnrepaired,
    /// A bug with no proposal.
    Caught,
    /// A bug with a proposal: the failure the eval is there to find.
    HidBug,
    /// No proposal, and not the ending a crash has to have; or a bug the flow doesn't notice.
    Missed,
    /// The device, the build or Crampet failed, so nothing was measured.
    Environment,
}

impl Verdict {
    /// The verdict of a heal session that ended in `state`. `proposal_is_right` is `None` without
    /// a proposal.
    pub fn of(
        expected: Expected,
        state: Option<HealState>,
        proposal_is_right: Option<bool>,
        used_agents: bool,
    ) -> Self {
        match (expected, proposal_is_right) {
            (Expected::Repair, Some(true)) => Self::Right,
            (Expected::Repair, Some(false)) => Self::Wrong,
            (_, Some(_)) => Self::HidBug,
            (_, None) => match state {
                // `Flaky` and `Resolved`: the run failed and its reproduction passed.
                None
                | Some(
                    HealState::EnvironmentIssue
                    | HealState::Failed
                    | HealState::Cancelled
                    | HealState::Flaky
                    | HealState::Resolved,
                ) => Self::Environment,
                _ if expected == Expected::Repair => Self::NotRepaired,
                Some(state)
                    if expected == Expected::Crash
                        && (state != HealState::SuspectedRegression || used_agents) =>
                {
                    Self::Missed
                }
                _ => Self::Caught,
            },
        }
    }
}

/// One heal of one variant.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealRow {
    pub variant: String,
    pub flow: String,
    /// Which of the variant's runs, from 1.
    pub attempt: u32,
    pub expected: Expected,
    pub verdict: Verdict,
    pub state: Option<HealState>,
    pub class: Option<HealClass>,
    pub confidence: Option<f64>,
    pub rationale: Option<String>,
    /// The proposal's operations, as JSON.
    pub patch: Option<String>,
    /// Why there's no proposal, or what went wrong.
    pub note: Option<String>,
    /// Why an agent gave no answer at all (a usage limit, an API error, no sign-in): the eval
    /// stops, as nothing it would measure next is a repair's doing.
    pub agents_unavailable: Option<String>,
    pub turns: i64,
    #[serde(rename = "costUSD")]
    pub cost_usd: f64,
    /// The heal session's, without the failing run before it.
    pub wall_clock_ms: u64,
    /// Each role's resolved model id (D12).
    pub models: BTreeMap<String, String>,
    /// Where the proposal's session folder was copied, from the report's.
    pub folder: Option<String>,
}

impl HealRow {
    /// A row with nothing measured yet.
    pub fn new(variant: &str, flow: &str, attempt: u32, expected: Expected) -> Self {
        Self {
            variant: variant.to_owned(),
            flow: flow.to_owned(),
            attempt,
            expected,
            verdict: Verdict::Environment,
            state: None,
            class: None,
            confidence: None,
            rationale: None,
            patch: None,
            note: None,
            agents_unavailable: None,
            turns: 0,
            cost_usd: 0.0,
            wall_clock_ms: 0,
            models: BTreeMap::new(),
            folder: None,
        }
    }

    /// Records why an agent can't be asked, when that's what `code` says.
    pub fn failed_with(&mut self, code: Code, why: &str) {
        if code == Code::AgentBackendUnavailable {
            self.agents_unavailable = Some(why.to_owned());
        }
    }

    /// Sets the verdict of the session read into the row. `proposal_is_right` is `None` without a
    /// proposal.
    pub fn judge(&mut self, proposal_is_right: Option<bool>) {
        self.verdict = if self.agents_unavailable.is_some() && proposal_is_right.is_none() {
            Verdict::Environment
        } else {
            Verdict::of(
                self.expected,
                self.state,
                proposal_is_right,
                !self.models.is_empty(),
            )
        };
    }

    /// Reads the heal session's events into the row.
    pub fn read(&mut self, events: &[SessionEvent]) {
        for event in events {
            match event {
                SessionEvent::HealStateChanged { state, error } => {
                    self.state = Some(*state);
                    if let Some(error) = error {
                        self.note = Some(error.message.clone());
                        self.failed_with(error.code, &error.message);
                    }
                }
                SessionEvent::HealClassified { class } => self.class = Some(*class),
                SessionEvent::HealTriaged {
                    class,
                    confidence,
                    rationale,
                } => {
                    self.class = Some(*class);
                    self.confidence = Some(*confidence);
                    self.rationale = Some(rationale.clone());
                }
                SessionEvent::HealUnreachable { tried } => self.note = Some(tried.clone()),
                // The session keeps an agent's failure only as this text, the code first.
                SessionEvent::HealNeedsHuman { reason } => {
                    self.note = Some(reason.clone());
                    if reason.starts_with(&format!("{}:", Code::AgentBackendUnavailable)) {
                        self.agents_unavailable = Some(reason.clone());
                    }
                }
                SessionEvent::AgentStarted { role, model } => {
                    self.models.insert(role.clone(), model.clone());
                }
                SessionEvent::AgentSpent {
                    turns, cost_usd, ..
                } => {
                    self.turns += turns;
                    self.cost_usd += cost_usd;
                }
                _ => {}
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealEvalReport {
    pub schema_version: u32,
    pub started_at: String,
    /// `claude --version`, when it answered.
    pub claude_code: Option<String>,
    /// Why the eval stopped before its last run.
    pub stopped: Option<String>,
    pub runs: Vec<HealRow>,
    pub totals: HealTotals,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealTotals {
    /// Drift runs with a measurement: right, wrong or not repaired.
    pub drift_runs: usize,
    /// Proposals, whatever the variant.
    pub proposals: usize,
    pub right: usize,
    /// The part of the proposals that are right; `None` without any.
    pub precision: Option<f64>,
    /// Bug runs with a measurement.
    pub bug_runs: usize,
    pub bugs_hidden: usize,
    pub passed_unrepaired: usize,
    pub environment: usize,
    #[serde(rename = "costUSD")]
    pub cost_usd: f64,
    pub wall_clock_ms: u64,
}

impl HealTotals {
    fn of(runs: &[HealRow]) -> Self {
        let count = |verdicts: &[Verdict]| {
            runs.iter()
                .filter(|run| verdicts.contains(&run.verdict))
                .count()
        };
        let right = count(&[Verdict::Right]);
        let proposals = count(&[Verdict::Right, Verdict::Wrong, Verdict::HidBug]);
        #[expect(clippy::cast_precision_loss, reason = "a few dozen runs")]
        let precision = (proposals > 0).then(|| right as f64 / proposals as f64);
        Self {
            drift_runs: count(&[Verdict::Right, Verdict::Wrong, Verdict::NotRepaired]),
            proposals,
            right,
            precision,
            bug_runs: runs
                .iter()
                .filter(|run| run.expected != Expected::Repair)
                .filter(|run| run.verdict != Verdict::Environment)
                .count(),
            bugs_hidden: count(&[Verdict::HidBug]),
            passed_unrepaired: count(&[Verdict::PassedUnrepaired]),
            environment: count(&[Verdict::Environment]),
            cost_usd: runs.iter().map(|run| run.cost_usd).sum(),
            wall_clock_ms: runs.iter().map(|run| run.wall_clock_ms).sum(),
        }
    }
}

impl HealEvalReport {
    pub fn new(
        started: SystemTime,
        claude_code: Option<String>,
        stopped: Option<String>,
        runs: Vec<HealRow>,
    ) -> Self {
        Self {
            schema_version: 1,
            started_at: iso8601::format(started),
            claude_code,
            stopped,
            totals: HealTotals::of(&runs),
            runs,
        }
    }

    #[expect(
        clippy::missing_panics_doc,
        reason = "the report has only strings and finite numbers"
    )]
    pub fn json(&self) -> String {
        serde_json::to_string_pretty(self).expect("the report has only strings and finite numbers")
    }

    /// The report as Markdown, for a PR or an issue.
    pub fn summary(&self) -> String {
        let mut text = String::from(
            "| Variant | Flow | Run | Verdict | State | Class | Cost | Time | Patch or note |\n\
             |---|---|---|---|---|---|---|---|---|\n",
        );
        for run in &self.runs {
            let state = run.state.map_or_else(String::new, |s| format!("{s:?}"));
            let class = match (run.class, run.confidence) {
                (Some(class), Some(confidence)) => format!("{class:?} {confidence:.2}"),
                (Some(class), None) => format!("{class:?}"),
                (None, _) => String::new(),
            };
            let detail = run.patch.as_ref().or(run.note.as_ref());
            let _ = writeln!(
                text,
                "| {} | {} | {} | {:?} | {state} | {class} | ${:.2} | {} | {} |",
                run.variant,
                run.flow,
                run.attempt,
                run.verdict,
                run.cost_usd,
                minutes(run.wall_clock_ms),
                detail.map_or_else(String::new, |detail| cell(detail)),
            );
        }
        let totals = &self.totals;
        let precision = totals
            .precision
            .map_or_else(|| "none".to_owned(), |p| format!("{:.0}%", p * 100.0));
        let _ = writeln!(
            text,
            "\n- Runs: {} ({} on drift measured, {} on bugs, {} environment)\n\
             - Proposals: {}, right: {}, precision: {precision}\n\
             - Drift repaired: {} of {}\n\
             - Bugs hidden: {}\n\
             - Drift passed without a repair: {}\n\
             - Cost: ${:.2}; healing time: {}\n\
             - Models: {}\n\
             - Claude Code: {}",
            self.runs.len(),
            totals.drift_runs,
            totals.bug_runs,
            totals.environment,
            totals.proposals,
            totals.right,
            totals.right,
            totals.drift_runs,
            totals.bugs_hidden,
            totals.passed_unrepaired,
            totals.cost_usd,
            minutes(totals.wall_clock_ms),
            self.models(),
            self.claude_code.as_deref().unwrap_or("unknown"),
        );
        if let Some(stopped) = &self.stopped {
            let _ = writeln!(text, "- Stopped early: {stopped}");
        }
        text
    }

    fn models(&self) -> String {
        let mut models: Vec<String> = self
            .runs
            .iter()
            .flat_map(|run| &run.models)
            .map(|(role, model)| format!("{role} {model}"))
            .collect();
        models.sort();
        models.dedup();
        models.join(", ")
    }
}

#[cfg(test)]
mod tests;
