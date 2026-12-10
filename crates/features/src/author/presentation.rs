//! `AuthoringViewState+Presentation.swift`: the Author screen's words, tones and identities for
//! what the session's log holds. The design system and the agent feed never see the domain
//! (ADR-0014), so authoring states map to them here.

use std::time::SystemTime;

use crampet_agent_feed::{AgentIdentity, ChecklistItem, ChecklistState, TraceStatus};
use crampet_design_system::{ColorToken, Icon, StatusTone};
use crampet_engine::session_event::{AuthoringState, LogLevel, TraceAction, TraceOutcome};
use crampet_execution::RunResultStatus;
use crampet_workspace::authoring::{AuthoringViewState, FeedKind, PlanProgress, Verification};

/// `1 step`, `2 steps`: what Swift's `^[…](inflect: true)` writes.
pub fn counted(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

pub fn status_title(state: &AuthoringViewState) -> &'static str {
    match state.phase {
        None | Some(AuthoringState::Planning) => "Planning",
        Some(AuthoringState::AwaitingPlanReview) => "Review the plan",
        Some(AuthoringState::Preparing) => "Preparing",
        Some(AuthoringState::Exploring) => "Exploring",
        Some(AuthoringState::NeedsInput) => {
            if state
                .question
                .as_ref()
                .is_some_and(|q| !q.confirms.is_empty())
            {
                "Needs your OK"
            } else {
                "Needs an answer"
            }
        }
        Some(AuthoringState::AwaitingReview) => "Review the walk",
        Some(AuthoringState::Synthesizing) => "Writing",
        Some(AuthoringState::Verifying) => "Verifying",
        Some(AuthoringState::AwaitingSave) => "Ready to save",
        Some(AuthoringState::Done) => "Saved",
        Some(AuthoringState::Failed) => "Failed",
        Some(AuthoringState::Cancelled) => "Cancelled",
    }
}

pub fn status_tone(state: &AuthoringViewState) -> StatusTone {
    match state.phase {
        None
        | Some(
            AuthoringState::Planning
            | AuthoringState::Preparing
            | AuthoringState::Exploring
            | AuthoringState::Synthesizing
            | AuthoringState::Verifying,
        ) => StatusTone::Running,
        Some(
            AuthoringState::AwaitingPlanReview
            | AuthoringState::NeedsInput
            | AuthoringState::AwaitingReview
            | AuthoringState::AwaitingSave,
        ) => StatusTone::Attention,
        Some(AuthoringState::Done) => StatusTone::Pass,
        Some(AuthoringState::Failed) => StatusTone::Fail,
        Some(AuthoringState::Cancelled) => StatusTone::Neutral,
    }
}

/// `authored.sign-in · staging`.
pub fn setup_line(state: &AuthoringViewState) -> String {
    let parts: Vec<&str> = [
        state
            .flow_id
            .as_ref()
            .map(crampet_primitives::FlowId::as_str),
        state.environment.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() {
        "Waiting for the log".into()
    } else {
        parts.join(" · ")
    }
}

/// `sonnet-5-5 · $0.02`: the model at work and what the session spent.
pub fn context_line(state: &AuthoringViewState) -> Option<String> {
    let cost = state.cost_usd();
    let parts: Vec<String> = [
        state
            .current_model()
            .map(|model| short_model(model).to_owned()),
        (cost > 0.).then(|| dollars(cost)),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Where the plan is before it's approved, in the checklist's place: `Drafting…`.
pub fn plan_status(state: &AuthoringViewState) -> Option<String> {
    Some(match state.plan_progress()? {
        PlanProgress::Drafting => "Drafting…".into(),
        PlanProgress::Revising => "Revising…".into(),
        PlanProgress::InReview { steps } => {
            format!("{} · waiting for your review", counted(steps, "step"))
        }
    })
}

fn rank(phase: AuthoringState) -> usize {
    const ORDER: [AuthoringState; 9] = [
        AuthoringState::Planning,
        AuthoringState::AwaitingPlanReview,
        AuthoringState::Preparing,
        AuthoringState::Exploring,
        AuthoringState::NeedsInput,
        AuthoringState::AwaitingReview,
        AuthoringState::Synthesizing,
        AuthoringState::Verifying,
        AuthoringState::AwaitingSave,
    ];
    ORDER.iter().position(|p| *p == phase).unwrap_or(0)
}

/// The approved plan's steps, then the stages after the walk, as the checklist ticks them off.
pub fn checklist(state: &AuthoringViewState) -> Vec<Vec<ChecklistItem>> {
    let Some(plan) = state.plan.as_ref().filter(|_| state.is_plan_approved) else {
        return Vec::new();
    };
    let done = state.phase == Some(AuthoringState::Done);
    let reached = rank(if done {
        AuthoringState::AwaitingSave
    } else {
        state.reached_phase()
    });
    let walked = reached > rank(AuthoringState::NeedsInput);
    let walking = matches!(
        state.phase,
        Some(AuthoringState::Exploring | AuthoringState::NeedsInput)
    );
    let marked = state.marked_steps.len();
    let steps = plan
        .intents
        .iter()
        .enumerate()
        .map(|(index, intent)| {
            let item = if walked || index < marked {
                ChecklistState::Done
            } else if walking && index == marked {
                ChecklistState::Current
            } else {
                ChecklistState::Pending
            };
            ChecklistItem::new(intent.clone(), item)
        })
        .collect();
    let stages = [
        ("Review", AuthoringState::AwaitingReview),
        ("Write", AuthoringState::Synthesizing),
        ("Verify", AuthoringState::Verifying),
        ("Save", AuthoringState::AwaitingSave),
    ];
    let after = stages
        .into_iter()
        .map(|(title, stage)| {
            let item = if done || reached > rank(stage) {
                ChecklistState::Done
            } else if reached == rank(stage) && !state.is_over() {
                ChecklistState::Current
            } else {
                ChecklistState::Pending
            };
            ChecklistItem::new(title, item)
        })
        .collect();
    vec![steps, after]
}

/// Where the walk is: `Step 2 of 3`.
pub fn walk_progress(state: &AuthoringViewState) -> Option<String> {
    let count = state.plan.as_ref()?.intents.len();
    if count == 0 {
        return None;
    }
    let at = (state.marked_steps.len() + 1).min(count);
    Some(format!("Step {at} of {count}"))
}

/// What's under way while nothing waits for the person, and who's doing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveWork {
    pub agent: AgentIdentity,
    pub title: &'static str,
    /// Drawn inside the last item, the agent's own turn or Crampet's work, rather than as its own.
    pub in_turn: bool,
}

impl LiveWork {
    fn new(agent: AgentIdentity, title: &'static str) -> Self {
        Self {
            agent,
            title,
            in_turn: false,
        }
    }

    fn in_turn(mut self) -> Self {
        self.in_turn = true;
        self
    }
}

/// What's under way while nothing waits for the person, and where the feed draws it; `feed_last`
/// is the feed's last item's kind.
pub fn live(state: &AuthoringViewState, feed_last: Option<&FeedKind>) -> Option<LiveWork> {
    let Some(phase) = state.phase else {
        return Some(LiveWork::new(agent("planner"), "Drafting a plan"));
    };
    if state.is_over() || state.awaits_reply() {
        return None;
    }
    match phase {
        AuthoringState::Planning => Some(LiveWork::new(
            agent("planner"),
            if state.plan.is_none() {
                "Drafting a plan"
            } else {
                "Revising the plan"
            },
        )),
        AuthoringState::Exploring => Some(match feed_last {
            Some(FeedKind::Turn(turn)) if turn.role == "operator" => {
                LiveWork::new(agent("operator"), "Working").in_turn()
            }
            _ => LiveWork::new(agent("operator"), "Starting on the device"),
        }),
        AuthoringState::Preparing | AuthoringState::Synthesizing | AuthoringState::Verifying => {
            let work = LiveWork::new(crampet(), work_title(phase));
            Some(if matches!(feed_last, Some(FeedKind::Work(_))) {
                work.in_turn()
            } else {
                work
            })
        }
        _ => None,
    }
}

/// The divider that opens the phase's stretch of the feed.
pub fn marker_title(phase: AuthoringState) -> &'static str {
    match phase {
        AuthoringState::Preparing => "Prepare",
        AuthoringState::Exploring => "Explore",
        AuthoringState::Synthesizing => "Write",
        AuthoringState::Verifying => "Verify",
        _ => "",
    }
}

/// What's under way, in the present tense.
pub fn work_title(phase: AuthoringState) -> &'static str {
    match phase {
        AuthoringState::Planning => "Drafting a plan",
        AuthoringState::Preparing => "Building the app and preparing the simulator",
        AuthoringState::Exploring => "Walking the plan on the device",
        AuthoringState::Synthesizing => "Writing the flow from the walk",
        AuthoringState::Verifying => "Verifying the draft from a clean launch",
        _ => "",
    }
}

/// Crampet's own steps between the agents' turns.
pub fn crampet() -> AgentIdentity {
    AgentIdentity::new("Crampet", ColorToken::InkMuted)
}

/// The role's name and tint, as the feed and the inspector name it.
pub fn agent(role: &str) -> AgentIdentity {
    match role {
        "planner" => AgentIdentity::new("Planner", ColorToken::Iris),
        "operator" => AgentIdentity::new("Operator", ColorToken::Glacier),
        "synthesiser" | "synthesizer" => AgentIdentity::new("Synthesiser", ColorToken::Ember),
        _ => AgentIdentity::new(role_title(role), ColorToken::InkMuted),
    }
}

/// An action's title: its verb, then its target in code type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionTitle {
    pub verb: String,
    pub target: Option<String>,
}

impl ActionTitle {
    /// `Tapped #home.continue`, for where one string has to do.
    pub fn plain(&self) -> String {
        match &self.target {
            Some(target) => format!("{} {target}", self.verb),
            None => self.verb.clone(),
        }
    }
}

/// `Tapped #home.continue`; `Couldn't tap #home.continue` when it was refused.
pub fn action_title(action: &TraceAction) -> ActionTitle {
    let verb = if action.outcome == TraceOutcome::Failed {
        format!("Couldn't {}", tool_verb(&action.tool))
    } else {
        tool_past_tense(&action.tool)
    };
    ActionTitle {
        verb,
        target: action.target.clone(),
    }
}

/// What it typed, or why it didn't change the screen.
pub fn action_note(action: &TraceAction) -> Option<String> {
    match action.outcome {
        TraceOutcome::Changed => action.detail.as_ref().map(|d| format!("“{d}”")),
        TraceOutcome::Unchanged => Some("no change".into()),
        TraceOutcome::TimedOut => Some("timed out".into()),
        TraceOutcome::Failed => Some(
            action
                .message
                .as_deref()
                .and_then(refusal_code)
                .unwrap_or_else(|| "refused".into()),
        ),
    }
}

pub fn action_status(action: &TraceAction) -> TraceStatus {
    match action.outcome {
        TraceOutcome::Changed | TraceOutcome::Unchanged => TraceStatus::Done,
        TraceOutcome::TimedOut => TraceStatus::Warning,
        TraceOutcome::Failed => TraceStatus::Failed,
    }
}

pub fn action_icon(action: &TraceAction) -> Icon {
    match action.tool.as_str() {
        "tap" | "long_press" => Icon::Pointer,
        "fill" => Icon::TextCursorInput,
        "fill_secret" => Icon::KeyRound,
        "swipe" | "scroll" => Icon::Hand,
        "back" => Icon::ChevronLeft,
        "handle_alert" => Icon::MessageCircleWarning,
        "hide_keyboard" => Icon::Keyboard,
        "relaunch" => Icon::RotateCw,
        "wait_for" => Icon::Hourglass,
        "observe" => Icon::Eye,
        "screenshot" => Icon::Camera,
        _ => Icon::Wrench,
    }
}

pub fn log_status(level: LogLevel) -> TraceStatus {
    match level {
        LogLevel::Warning => TraceStatus::Warning,
        LogLevel::Error => TraceStatus::Failed,
        LogLevel::Debug | LogLevel::Info => TraceStatus::Done,
    }
}

pub fn log_icon(level: LogLevel) -> Icon {
    match level {
        LogLevel::Warning => Icon::TriangleAlert,
        LogLevel::Error => Icon::OctagonX,
        LogLevel::Debug | LogLevel::Info => Icon::Info,
    }
}

/// The tool as a verb after "Couldn't": `long_press` as `long-press`.
fn tool_verb(tool: &str) -> String {
    match tool {
        "long_press" => "long-press".into(),
        "fill_secret" => "fill a secret in".into(),
        "handle_alert" => "answer the alert".into(),
        "hide_keyboard" => "hide the keyboard".into(),
        "wait_for" => "wait for".into(),
        "observe" => "read the screen".into(),
        "screenshot" => "take a screenshot".into(),
        _ => tool.replace('_', " "),
    }
}

fn tool_past_tense(tool: &str) -> String {
    match tool {
        "tap" => "Tapped".into(),
        "long_press" => "Long-pressed".into(),
        "fill" => "Filled".into(),
        "fill_secret" => "Filled a secret in".into(),
        "swipe" => "Swiped".into(),
        "scroll" => "Scrolled".into(),
        "back" => "Went back".into(),
        "handle_alert" => "Answered the alert".into(),
        "hide_keyboard" => "Hid the keyboard".into(),
        "relaunch" => "Relaunched the app".into(),
        "wait_for" => "Waited for".into(),
        "observe" => "Read the screen".into(),
        "screenshot" => "Took a screenshot".into(),
        _ => role_title(&tool.replace('_', " ")),
    }
}

/// `confirmation required` from `CONFIRMATION_REQUIRED: …`: a refusal's code, when it leads.
fn refusal_code(message: &str) -> Option<String> {
    let (head, _) = message.split_once(':')?;
    if head.is_empty() || !head.chars().all(|c| c.is_uppercase() || c == '_') {
        return None;
    }
    Some(head.replace('_', " ").to_lowercase())
}

/// A log line's lead, before its first `: `, and whether there's more after it.
pub fn lead(message: &str) -> (String, bool) {
    let line = first_line(message);
    match line.split_once(": ") {
        Some((head, _)) => (head.to_owned(), true),
        None => (line.to_owned(), line != message),
    }
}

/// The first line, cut to 60 characters, for quoting in a one-line note.
pub fn excerpt(text: &str) -> String {
    let text = text.trim();
    let line = first_line(text);
    if line.chars().count() > 60 {
        let cut: String = line.chars().take(59).collect();
        return cut + "…";
    }
    if line == text {
        line.to_owned()
    } else {
        format!("{line}…")
    }
}

/// Swift's `split(whereSeparator: \.isNewline).first`: empty lines are skipped.
fn first_line(text: &str) -> &str {
    text.split([
        '\n', '\r', '\u{2028}', '\u{2029}', '\u{0B}', '\u{0C}', '\u{85}',
    ])
    .find(|line| !line.is_empty())
    .unwrap_or(text)
}

/// `sonnet-5-5` from `claude-sonnet-5-5`: every agent is Claude, so the family says it.
pub fn short_model(model: &str) -> &str {
    model.strip_prefix("claude-").unwrap_or(model)
}

/// `operator` as `Operator`, for a role's name in a sentence.
pub fn role_title(role: &str) -> String {
    let mut chars = role.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `Passed 3 of 3 runs from a clean launch`, or which run failed, where and why.
pub fn verdict(verification: &Verification) -> String {
    let Verification { run, runs, result } = verification;
    match result.status {
        RunResultStatus::Passed => format!("Passed {run} of {runs} runs from a clean launch"),
        RunResultStatus::Failed | RunResultStatus::Error => {
            let at = result
                .stopped_at
                .as_ref()
                .map_or_default(|path| format!(" at {path}"));
            let why = result.error.as_ref().map_or_else(
                || raw_status(result.status).to_owned(),
                |e| e.message.clone(),
            );
            format!("Run {run} of {runs} failed{at}: {why}")
        }
    }
}

/// The status as the log writes it, where Swift quoted its raw value.
fn raw_status(status: RunResultStatus) -> &'static str {
    match status {
        RunResultStatus::Passed => "passed",
        RunResultStatus::Failed => "failed",
        RunResultStatus::Error => "error",
    }
}

/// `$0.02`: what an agent spent, as `crampet author` prints it.
pub fn dollars(cost: f64) -> String {
    format!("${cost:.2}")
}

/// `01:42`: how far into the session `at` is.
pub fn clock_since(at: SystemTime, start: SystemTime) -> String {
    let seconds = at.duration_since(start).map_or(0, |d| d.as_secs());
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    // AuthoringPresentationTests/theModelDropsOnlyALeadingClaude()
    #[test]
    fn the_model_drops_only_a_leading_claude() {
        assert_eq!(short_model("claude-sonnet-5-5"), "sonnet-5-5");
        assert_eq!(short_model("my-claude-model"), "my-claude-model");
    }

    // AuthoringPresentationTests/anExcerptIsTheFirstLineCut()
    #[test]
    fn an_excerpt_is_the_first_line_cut() {
        assert_eq!(excerpt("The default one"), "The default one");
        assert_eq!(excerpt("  The default one\n"), "The default one");
        assert_eq!(excerpt("First\nSecond"), "First…");
        assert_eq!(excerpt(&"a".repeat(80)), "a".repeat(59) + "…");
    }

    #[test]
    fn a_refusal_names_its_leading_code() {
        assert_eq!(
            refusal_code("CONFIRMATION_REQUIRED: tap Delete").as_deref(),
            Some("confirmation required")
        );
        assert_eq!(refusal_code("Not a code: here"), None);
        assert_eq!(refusal_code("no colon"), None);
    }

    #[test]
    fn a_log_lead_is_before_its_first_colon() {
        assert_eq!(lead("Built: 3 targets"), ("Built".into(), true));
        assert_eq!(lead("Plain"), ("Plain".into(), false));
        assert_eq!(lead("One\nTwo"), ("One".into(), true));
    }

    #[test]
    fn counts_inflect() {
        assert_eq!(counted(1, "step"), "1 step");
        assert_eq!(counted(3, "step"), "3 steps");
    }
}
