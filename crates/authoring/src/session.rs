//! Turning one intent into a golden flow: the aggregate of the Authoring context.

use std::collections::HashSet;
use std::fmt;

use crampet_flows::Flow;
use crampet_primitives::{CrampetError, FlowId, ProjectId, SessionId};

use crate::event::AuthoringEvent;
use crate::explorer::ExplorationReport;
use crate::plan::Plan;
use crate::{invalid, is_blank};

/// Turning one intent into a golden flow: the aggregate of the Authoring context and its state
/// machine (docs/03-domain-model.md, Authoring session; D50).
///
/// It decides, it doesn't act: Engine runs the agents, the device and the synthesizer, and feeds
/// what they return to `handle` along with the human's replies. Each input either moves the
/// session and returns the events that record it, or fails with `INVALID_ARGS` and leaves the
/// session as it was. The trace isn't held here: `AgentTools` records it in the session's
/// folder.
#[derive(Debug, Clone, PartialEq)]
pub struct AuthoringSession {
    id: SessionId,
    project_id: ProjectId,
    intent: String,
    flows: HashSet<FlowId>,
    max_synthesis_attempts: usize,
    state: State,
    plan: Option<Plan>,
    question: Option<String>,
    report: Option<ExplorationReport>,
    draft: Option<Flow>,
    synthesis_attempts: usize,
    error: Option<CrampetError>,
    saved_flow: Option<FlowId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Planning,
    AwaitingPlanReview,
    /// Engine builds the app, prepares the device and runs the plan's reused flows.
    Preparing,
    Exploring,
    NeedsInput,
    AwaitingReview,
    Synthesizing,
    Verifying,
    AwaitingSave,
    Done,
    Failed,
    Cancelled,
}

impl State {
    pub const ALL: [State; 12] = [
        State::Planning,
        State::AwaitingPlanReview,
        State::Preparing,
        State::Exploring,
        State::NeedsInput,
        State::AwaitingReview,
        State::Synthesizing,
        State::Verifying,
        State::AwaitingSave,
        State::Done,
        State::Failed,
        State::Cancelled,
    ];

    pub fn is_terminal(self) -> bool {
        matches!(self, State::Done | State::Failed | State::Cancelled)
    }

    /// Swift's raw value, as the event log and error messages spell it.
    pub fn as_str(self) -> &'static str {
        match self {
            State::Planning => "planning",
            State::AwaitingPlanReview => "awaitingPlanReview",
            State::Preparing => "preparing",
            State::Exploring => "exploring",
            State::NeedsInput => "needsInput",
            State::AwaitingReview => "awaitingReview",
            State::Synthesizing => "synthesizing",
            State::Verifying => "verifying",
            State::AwaitingSave => "awaitingSave",
            State::Done => "done",
            State::Failed => "failed",
            State::Cancelled => "cancelled",
        }
    }
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What moves a session: the agents' and Engine's results, and the human's replies (`reply`).
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Planned(Plan),
    /// The human's edited plan, replacing the current one (D52).
    EditPlan(Plan),
    /// Plan again, with the human's feedback on the current plan.
    RevisePlan {
        feedback: String,
    },
    ApprovePlan,
    /// The app is built, the device ready and the reused flows ran.
    Prepared,
    Asked {
        question: String,
    },
    Answer(String),
    Explored(ExplorationReport),
    /// Explore more, with the human's feedback on the recording.
    RejectRecording {
        feedback: String,
    },
    ApproveRecording,
    Synthesized(Box<Flow>),
    /// Every verification run passed.
    Verified,
    /// A verification run failed: synthesize again while attempts remain.
    VerificationFailed(CrampetError),
    /// Engine wrote the draft to the project's flows.
    Saved(FlowId),
    /// Anything that stops the session: a budget, the device, the build, an agent.
    Fail(CrampetError),
    Cancel,
}

impl Input {
    /// What it asks for, as an error names it: "Can't approve the plan while …".
    fn action(&self) -> &'static str {
        match self {
            Input::Planned(_) => "take a plan",
            Input::EditPlan(_) => "edit the plan",
            Input::RevisePlan { .. } => "revise the plan",
            Input::ApprovePlan => "approve the plan",
            Input::Prepared => "start exploring",
            Input::Asked { .. } => "ask a question",
            Input::Answer(_) => "answer",
            Input::Explored(_) => "finish exploring",
            Input::RejectRecording { .. } => "reject the recording",
            Input::ApproveRecording => "approve the recording",
            Input::Synthesized(_) => "take a draft",
            Input::Verified | Input::VerificationFailed(_) => "take a verification",
            Input::Saved(_) => "save the flow",
            Input::Fail(_) => "fail",
            Input::Cancel => "cancel",
        }
    }
}

impl AuthoringSession {
    pub const DEFAULT_SYNTHESIS_ATTEMPTS: usize = 3;

    /// A session for `intent`, `planning`, and the events that record its start.
    pub fn start(
        id: SessionId,
        project_id: ProjectId,
        intent: &str,
        flows: HashSet<FlowId>,
        max_synthesis_attempts: usize,
    ) -> Result<(Self, Vec<AuthoringEvent>), CrampetError> {
        require_text(intent, "An intent")?;
        if max_synthesis_attempts == 0 {
            return Err(invalid("A session needs at least one synthesis attempt"));
        }
        let session = Self {
            id,
            project_id,
            intent: intent.to_owned(),
            flows,
            max_synthesis_attempts,
            state: State::Planning,
            plan: None,
            question: None,
            report: None,
            draft: None,
            synthesis_attempts: 0,
            error: None,
            saved_flow: None,
        };
        let events = vec![
            AuthoringEvent::Started {
                intent: intent.to_owned(),
            },
            AuthoringEvent::StateChanged(State::Planning),
        ];
        Ok((session, events))
    }

    pub fn id(&self) -> &SessionId {
        &self.id
    }

    pub fn project_id(&self) -> &ProjectId {
        &self.project_id
    }

    pub fn intent(&self) -> &str {
        &self.intent
    }

    /// The project's flows when the session started: the ones a plan can reuse.
    pub fn flows(&self) -> &HashSet<FlowId> {
        &self.flows
    }

    /// How many drafts verification may reject before the session fails.
    pub fn max_synthesis_attempts(&self) -> usize {
        self.max_synthesis_attempts
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn plan(&self) -> Option<&Plan> {
        self.plan.as_ref()
    }

    /// While it `needsInput`.
    pub fn question(&self) -> Option<&str> {
        self.question.as_deref()
    }

    /// The last exploration's, until the human rejects the recording.
    pub fn report(&self) -> Option<&ExplorationReport> {
        self.report.as_ref()
    }

    /// The last synthesized flow, kept when verification sends it back.
    pub fn draft(&self) -> Option<&Flow> {
        self.draft.as_ref()
    }

    pub fn synthesis_attempts(&self) -> usize {
        self.synthesis_attempts
    }

    /// Why it `failed`.
    pub fn error(&self) -> Option<&CrampetError> {
        self.error.as_ref()
    }

    /// Once it's `done`.
    pub fn saved_flow(&self) -> Option<&FlowId> {
        self.saved_flow.as_ref()
    }

    /// Applies `input` and returns the events it caused, the state change last. An input the
    /// current state doesn't take, or an invalid one, fails and changes nothing.
    pub fn handle(&mut self, input: Input) -> Result<Vec<AuthoringEvent>, CrampetError> {
        let mut next = self.clone();
        let events = next.apply(input)?;
        *self = next;
        Ok(events)
    }

    fn apply(&mut self, input: Input) -> Result<Vec<AuthoringEvent>, CrampetError> {
        use AuthoringEvent as Event;
        match (self.state, input) {
            (State::Planning, Input::Planned(plan)) => {
                plan.check_reused(&self.flows)?;
                self.plan = Some(plan.clone());
                Ok(self.after(vec![Event::PlanProposed(plan)], State::AwaitingPlanReview))
            }
            (State::AwaitingPlanReview, Input::EditPlan(plan)) => {
                plan.check_reused(&self.flows)?;
                self.plan = Some(plan.clone());
                Ok(vec![Event::PlanEdited(plan)])
            }
            (State::AwaitingPlanReview, Input::RevisePlan { feedback }) => {
                require_text(&feedback, "Feedback")?;
                Ok(self.after(
                    vec![Event::PlanRevisionRequested { feedback }],
                    State::Planning,
                ))
            }
            (State::AwaitingPlanReview, input @ Input::ApprovePlan) => {
                // `planned` set it on the way in.
                let Some(plan) = self.plan.clone() else {
                    return Err(self.illegal(&input));
                };
                plan.check_approvable()?;
                Ok(self.after(vec![Event::PlanApproved(plan)], State::Preparing))
            }
            (State::Preparing, Input::Prepared) => Ok(self.after(Vec::new(), State::Exploring)),
            (State::Exploring, Input::Asked { question }) => {
                require_text(&question, "A question")?;
                self.question = Some(question.clone());
                Ok(self.after(vec![Event::QuestionAsked(question)], State::NeedsInput))
            }
            (State::NeedsInput, Input::Answer(answer)) => {
                require_text(&answer, "An answer")?;
                self.question = None;
                Ok(self.after(vec![Event::QuestionAnswered(answer)], State::Exploring))
            }
            (State::Exploring, Input::Explored(report)) => {
                self.report = Some(report.clone());
                Ok(self.after(
                    vec![Event::ExplorationFinished(report)],
                    State::AwaitingReview,
                ))
            }
            (State::AwaitingReview, Input::RejectRecording { feedback }) => {
                require_text(&feedback, "Feedback")?;
                self.report = None;
                Ok(self.after(
                    vec![Event::RecordingRejected { feedback }],
                    State::Exploring,
                ))
            }
            (State::AwaitingReview, Input::ApproveRecording) => {
                Ok(self.after(vec![Event::RecordingApproved], State::Synthesizing))
            }
            (State::Synthesizing, Input::Synthesized(flow)) => {
                self.draft = Some((*flow).clone());
                self.synthesis_attempts += 1;
                let attempt = self.synthesis_attempts;
                Ok(self.after(
                    vec![Event::DraftSynthesized { flow, attempt }],
                    State::Verifying,
                ))
            }
            (State::Verifying, Input::Verified) => {
                Ok(self.after(vec![Event::VerificationPassed], State::AwaitingSave))
            }
            (State::Verifying, Input::VerificationFailed(error)) => {
                let failed = Event::VerificationFailed {
                    error: error.clone(),
                    attempt: self.synthesis_attempts,
                };
                Ok(if self.synthesis_attempts < self.max_synthesis_attempts {
                    self.after(vec![failed], State::Synthesizing)
                } else {
                    let mut events = vec![failed];
                    events.extend(self.fail(error));
                    events
                })
            }
            (State::AwaitingSave, Input::Saved(flow)) => {
                self.saved_flow = Some(flow.clone());
                Ok(self.after(vec![Event::FlowSaved(flow)], State::Done))
            }
            (state, Input::Fail(error)) if !state.is_terminal() => Ok(self.fail(error)),
            (state, Input::Cancel) if !state.is_terminal() => {
                Ok(self.after(Vec::new(), State::Cancelled))
            }
            (_, input) => Err(self.illegal(&input)),
        }
    }

    /// `facts`, then the move to `state`.
    fn after(&mut self, mut facts: Vec<AuthoringEvent>, state: State) -> Vec<AuthoringEvent> {
        self.state = state;
        facts.push(AuthoringEvent::StateChanged(state));
        facts
    }

    fn fail(&mut self, error: CrampetError) -> Vec<AuthoringEvent> {
        self.error = Some(error.clone());
        self.after(vec![AuthoringEvent::Failed(error)], State::Failed)
    }

    #[track_caller]
    fn illegal(&self, input: &Input) -> CrampetError {
        invalid(format!(
            "Can't {} while the authoring session is {}",
            input.action(),
            self.state
        ))
    }
}

fn require_text(text: &str, what: &str) -> Result<(), CrampetError> {
    if is_blank(text) {
        return Err(invalid(format!("{what} can't be empty")));
    }
    Ok(())
}
