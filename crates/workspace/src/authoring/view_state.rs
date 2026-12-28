use std::time::SystemTime;

use crampet_engine::session_event::{
    AuthoringState, FlowRecord, FlowText, LogLevel, PlanRecord, TraceAction,
};
use crampet_engine::session_event::{SessionEntry, SessionEvent};

use crampet_primitives::{CrampetError, FlowId};

use super::SynthesisReview;

/// The Operator's question; an answer that confirms allows `confirms`, the dangerous labels the
/// tools refused, once each.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Question {
    pub text: String,
    pub confirms: Vec<String>,
}

/// The walk the human reviews: what the Operator said it did, the steps it marked and the
/// checks it proposes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Recording {
    pub summary: String,
    pub steps: Vec<String>,
    pub assertions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Saved {
    pub flow_id: FlowId,
    /// Under `.crampet/flows`.
    pub path: String,
}

/// An agent role's `claude`: the model its alias resolved to and what its turns spent.
#[derive(Debug, Clone, PartialEq)]
pub struct Agent {
    pub role: String,
    pub model: String,
    pub turns: i64,
    pub cost_usd: f64,
}

/// One of a draft's verification runs: run `run` of the `runs` in a row that make it golden.
#[derive(Debug, Clone, PartialEq)]
pub struct Verification {
    pub run: i64,
    pub runs: i64,
    pub result: FlowRecord,
}

/// One line of the session's timeline.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// The session reached a phase that doesn't wait for the human.
    Phase(AuthoringState),
    PlanProposed(PlanRecord),
    /// The human sent the plan back.
    PlanRevisionRequested(String),
    PlanApproved(PlanRecord),
    AgentStarted {
        role: String,
        model: String,
    },
    Said {
        role: String,
        text: String,
    },
    /// `screen`: the picture of the screen it left, under the session's `artifacts/`.
    Action {
        action: TraceAction,
        screen: Option<String>,
    },
    StepMarked(String),
    Question(Question),
    Answer {
        answer: String,
        confirmed: Vec<String>,
    },
    RecordingFinished {
        summary: String,
    },
    /// The human rejected the walk.
    RecordingRejected(String),
    RecordingApproved,
    /// What the Synthesiser pass changed in the draft written from the walk, at the review's
    /// entry, once the draft it made is logged; `is_dropped` once that draft failed its
    /// verification and the deterministic one took its place.
    Reviewed {
        review: SynthesisReview,
        is_dropped: bool,
    },
    Draft {
        attempt: i64,
    },
    Verified {
        attempt: i64,
        verification: Verification,
    },
    Saved(Saved),
    Log(LogLevel, String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The entry's number in the log.
    pub id: u64,
    pub at: SystemTime,
    pub item: Item,
}

/// Where the plan is before it's approved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlanProgress {
    Drafting,
    Revising,
    InReview { steps: usize },
}

/// The draft the Synthesiser pass reviewed and its entry, until the pass's version is logged.
#[derive(Debug, Clone, PartialEq)]
struct Reviewed {
    flow: FlowText,
    entry: u64,
    at: SystemTime,
}

/// What the Author screen shows of an authoring session, folded from its events as
/// `crampet author` prints them: the plan, what the agents said and did, the question it waits
/// on, the recording, the draft and its verification, and the saved flow.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AuthoringViewState {
    /// `None` until the first state change.
    pub phase: Option<AuthoringState>,
    /// The last phase reached before the session ended, `planning` until one is: where a failure
    /// or a cancel stopped it.
    reached_phase: Option<AuthoringState>,
    /// Why it `failed`.
    pub error: Option<CrampetError>,
    pub intent: Option<String>,
    pub flow_id: Option<FlowId>,
    pub environment: Option<String>,
    /// The plan as last proposed or edited; what the review shows and `EditPlan` replaces.
    pub plan: Option<PlanRecord>,
    pub is_plan_approved: bool,
    /// The question the session waits on, until answered.
    pub question: Option<Question>,
    /// The steps the current walk has marked: a rejected walk's start over.
    pub marked_steps: Vec<String>,
    /// The checks those steps made on their own screens, which the recording lists before the
    /// final ones.
    pub marked_checks: Vec<String>,
    /// Ready once the Operator finishes, until it's rejected.
    pub recording: Option<Recording>,
    pub draft: Option<FlowText>,
    pub draft_attempt: i64,
    /// What the Synthesiser pass changed in the draft verified now; `None` when the pass failed,
    /// or the draft is the deterministic one after the pass's failed its verification.
    pub review: Option<SynthesisReview>,
    /// The pictures of the screen the Operator's actions left, under `artifacts/`, in order.
    pub screens: Vec<String>,
    /// The latest draft's latest verification run.
    pub verification: Option<Verification>,
    pub saved: Option<Saved>,
    /// In the order each started.
    pub agents: Vec<Agent>,
    pub timeline: Vec<Entry>,
    pub started_at: Option<SystemTime>,
    pub ended_at: Option<SystemTime>,
    pub last_seq: u64,
    deterministic: Option<Reviewed>,
}

impl AuthoringViewState {
    /// The fold of `entries`, as `apply` takes them one by one.
    pub fn of<'a>(entries: impl IntoIterator<Item = &'a SessionEntry>) -> Self {
        let mut state = Self::default();
        for entry in entries {
            state.apply(entry);
        }
        state
    }

    pub fn reached_phase(&self) -> AuthoringState {
        self.reached_phase.unwrap_or(AuthoringState::Planning)
    }

    pub fn is_over(&self) -> bool {
        self.phase.is_some_and(AuthoringState::is_terminal)
    }

    /// The plan's progress until it's approved; `None` once it is, or the session ended.
    pub fn plan_progress(&self) -> Option<PlanProgress> {
        if self.is_plan_approved || self.is_over() {
            return None;
        }
        match self.phase {
            None | Some(AuthoringState::Planning) => Some(if self.plan.is_none() {
                PlanProgress::Drafting
            } else {
                PlanProgress::Revising
            }),
            Some(AuthoringState::AwaitingPlanReview) => {
                self.plan.as_ref().map(|plan| PlanProgress::InReview {
                    steps: plan.intents.len(),
                })
            }
            _ => None,
        }
    }

    /// Whether the session waits for the human's reply.
    pub fn awaits_reply(&self) -> bool {
        self.phase.is_some_and(AuthoringState::awaits_reply)
    }

    /// What the agents spent so far.
    pub fn cost_usd(&self) -> f64 {
        self.agents.iter().map(|a| a.cost_usd).sum()
    }

    /// The model the session's latest agent runs on: the Operator's while it explores.
    pub fn current_model(&self) -> Option<&str> {
        self.agents.last().map(|a| a.model.as_str())
    }

    pub fn apply(&mut self, entry: &SessionEntry) {
        self.last_seq = entry.seq;
        if self.started_at.is_none() {
            self.started_at = Some(entry.at);
        }
        if let SessionEvent::DraftReviewed { deterministic } = &entry.event {
            self.deterministic = Some(Reviewed {
                flow: deterministic.clone(),
                entry: entry.seq,
                at: entry.at,
            });
        }
        if let Some(item) = self.item(&entry.event, entry.at) {
            self.timeline.push(Entry {
                id: entry.seq,
                at: entry.at,
                item,
            });
        }
    }

    /// Takes in the event, and returns the line the timeline shows for it, if any.
    #[expect(clippy::too_many_lines, reason = "one arm per event")]
    fn item(&mut self, event: &SessionEvent, time: SystemTime) -> Option<Item> {
        match event {
            SessionEvent::AuthoringStarted {
                intent,
                flow_id,
                environment,
                ..
            } => {
                self.intent = Some(intent.clone());
                self.flow_id = Some(flow_id.clone());
                self.environment.clone_from(environment);
                None
            }
            SessionEvent::AuthoringStateChanged { state, error } => {
                self.phase = Some(*state);
                self.error.clone_from(error);
                if state.is_terminal() {
                    self.ended_at = Some(time);
                } else {
                    self.reached_phase = Some(*state);
                }
                // A state that waits shows as its card; `planning` as the plan's line.
                (!state.awaits_reply() && *state != AuthoringState::Planning)
                    .then_some(Item::Phase(*state))
            }
            SessionEvent::PlanProposed { plan } => {
                self.plan = Some(plan.clone());
                Some(Item::PlanProposed(plan.clone()))
            }
            SessionEvent::PlanEdited { plan } => {
                self.plan = Some(plan.clone());
                None
            }
            SessionEvent::PlanRevisionRequested { feedback } => {
                Some(Item::PlanRevisionRequested(feedback.clone()))
            }
            SessionEvent::PlanApproved { plan } => {
                self.plan = Some(plan.clone());
                self.is_plan_approved = true;
                Some(Item::PlanApproved(plan.clone()))
            }
            SessionEvent::AgentStarted { role, model } => {
                match self.agents.iter_mut().find(|a| &a.role == role) {
                    Some(agent) => agent.model.clone_from(model),
                    None => self.agents.push(Agent {
                        role: role.clone(),
                        model: model.clone(),
                        turns: 0,
                        cost_usd: 0.0,
                    }),
                }
                Some(Item::AgentStarted {
                    role: role.clone(),
                    model: model.clone(),
                })
            }
            SessionEvent::AgentSaid { role, text } => Some(Item::Said {
                role: role.clone(),
                text: text.clone(),
            }),
            SessionEvent::AgentSpent {
                role,
                turns,
                cost_usd,
            } => {
                if let Some(agent) = self.agents.iter_mut().find(|a| &a.role == role) {
                    agent.turns += turns;
                    agent.cost_usd += cost_usd;
                }
                None
            }
            SessionEvent::TraceAction { action } => Some(Item::Action {
                action: action.clone(),
                screen: None,
            }),
            SessionEvent::ArtifactCreated { path } if is_screen(path) => {
                self.attach(path);
                None
            }
            SessionEvent::TraceStepMarked { intent, assertions } => {
                self.marked_steps.push(intent.clone());
                self.marked_checks.extend(assertions.iter().cloned());
                Some(Item::StepMarked(intent.clone()))
            }
            SessionEvent::QuestionAsked { question, confirms } => {
                let question = Question {
                    text: question.clone(),
                    confirms: confirms.clone(),
                };
                self.question = Some(question.clone());
                Some(Item::Question(question))
            }
            SessionEvent::QuestionAnswered { answer, confirmed } => {
                self.question = None;
                Some(Item::Answer {
                    answer: answer.clone(),
                    confirmed: confirmed.clone(),
                })
            }
            SessionEvent::ExplorationFinished {
                summary,
                assertions,
            } => {
                self.recording = Some(Recording {
                    summary: summary.clone(),
                    steps: self.marked_steps.clone(),
                    assertions: self.checks_with(assertions),
                });
                Some(Item::RecordingFinished {
                    summary: summary.clone(),
                })
            }
            SessionEvent::RecordingRejected { feedback } => {
                self.recording = None;
                self.marked_steps.clear();
                self.marked_checks.clear();
                Some(Item::RecordingRejected(feedback.clone()))
            }
            SessionEvent::RecordingApproved {} => Some(Item::RecordingApproved),
            SessionEvent::DraftSynthesized { attempt, flow } => {
                self.draft = Some(flow.clone());
                self.draft_attempt = *attempt;
                self.verification = None;
                self.review = self
                    .deterministic
                    .as_ref()
                    .map(|d| SynthesisReview::new(&d.flow.text, &flow.text));
                if let (Some(review), Some(deterministic)) = (&self.review, &self.deterministic) {
                    self.timeline.push(Entry {
                        id: deterministic.entry,
                        at: deterministic.at,
                        item: Item::Reviewed {
                            review: review.clone(),
                            is_dropped: false,
                        },
                    });
                } else if *attempt > 1 {
                    self.drop_review();
                }
                self.deterministic = None;
                Some(Item::Draft { attempt: *attempt })
            }
            SessionEvent::DraftVerified {
                attempt,
                run,
                runs,
                result,
            } => {
                let verification = Verification {
                    run: *run,
                    runs: *runs,
                    result: result.clone(),
                };
                self.verification = Some(verification.clone());
                Some(Item::Verified {
                    attempt: *attempt,
                    verification,
                })
            }
            SessionEvent::FlowSaved { flow_id, path } => {
                let saved = Saved {
                    flow_id: flow_id.clone(),
                    path: path.clone(),
                };
                self.saved = Some(saved.clone());
                Some(Item::Saved(saved))
            }
            SessionEvent::Log { level, message } => Some(Item::Log(*level, message.clone())),
            // `finish` is the recording's, which `ExplorationFinished` shows; `apply` keeps the
            // draft the pass reviewed; the rest are a run's or a heal's, and the verification's
            // evidence.
            SessionEvent::TraceFinished { .. }
            | SessionEvent::DraftReviewed { .. }
            | SessionEvent::ArtifactCreated { .. }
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
            | SessionEvent::HealNeedsHuman { .. } => None,
        }
    }

    /// Marks the last review dropped: its draft failed, and the deterministic one is verified
    /// now.
    fn drop_review(&mut self) {
        if let Some(Entry {
            item: Item::Reviewed { is_dropped, .. },
            ..
        }) = self
            .timeline
            .iter_mut()
            .rev()
            .find(|e| matches!(e.item, Item::Reviewed { .. }))
        {
            *is_dropped = true;
        }
    }

    /// The steps' checks, then `finals`, each once: `finish` repeating a step's check lists it
    /// there only.
    fn checks_with(&self, finals: &[String]) -> Vec<String> {
        let mut checks: Vec<String> = Vec::new();
        for check in self.marked_checks.iter().chain(finals) {
            if !checks.contains(check) {
                checks.push(check.clone());
            }
        }
        checks
    }

    /// Gives the latest action the picture logged after it.
    fn attach(&mut self, path: &str) {
        self.screens.push(path.to_owned());
        if let Some(Entry {
            item: Item::Action { screen, .. },
            ..
        }) = self
            .timeline
            .iter_mut()
            .rev()
            .find(|e| matches!(e.item, Item::Action { .. }))
        {
            *screen = Some(path.to_owned());
        }
    }
}

/// Whether `path` is under the folder where Engine keeps the pictures of the screen the
/// Operator's actions left; no flow's evidence folder can take its name.
fn is_screen(path: &str) -> bool {
    path.strip_prefix(SessionEvent::WALK_SCREENS_FOLDER)
        .is_some_and(|rest| rest.starts_with('/'))
}
