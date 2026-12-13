use std::collections::HashMap;
use std::time::SystemTime;

use crampet_engine::session_event::{AuthoringState, LogLevel, PlanRecord, TraceAction};
use crampet_primitives::Keyword;
use crampet_projects::config::AgentRole;

use super::view_state::{Agent, Entry, Item, Question, Verification};
use super::{AuthoringViewState, SynthesisReview};

/// One item of the Author screen's feed, folded from the timeline: an agent's turn, the
/// person's decision as a note, a phase's divider, or Crampet's own work between turns.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedItem {
    /// The number of the first log entry it shows, stable as the feed grows.
    pub id: u64,
    pub kind: FeedKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FeedKind {
    Marker(AuthoringState, SystemTime),
    Turn(Turn),
    Note(Note),
    /// Crampet's own steps outside an agent's turn: the draft, its verification, a warning.
    Work(Vec<FeedStep>),
}

/// What one agent said and did from its start until the person answered it or the phase
/// changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub role: String,
    /// What its alias resolved to, when the log says.
    pub model: Option<String>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Text(String),
    /// What the Synthesiser pass changed in the draft; `is_dropped` once its draft failed and
    /// the deterministic one took its place.
    Review {
        review: SynthesisReview,
        is_dropped: bool,
    },
    /// `is_revision` once the person sent an earlier plan back.
    Plan {
        plan: PlanRecord,
        is_revision: bool,
    },
    /// Steps in a row, between two things the agent said.
    Steps {
        steps: Vec<FeedStep>,
        from: SystemTime,
        to: SystemTime,
    },
    Question(Question),
    Recording {
        summary: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum FeedStep {
    /// `screen`: the picture of the screen it left, under the session's `artifacts/`.
    Action {
        action: TraceAction,
        screen: Option<String>,
    },
    StepMarked(String),
    Log(LogLevel, String),
    Draft {
        attempt: i64,
    },
    Verified {
        attempt: i64,
        verification: Verification,
    },
}

/// The person's decision, as a line in the feed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Note {
    PlanSentBack(String),
    /// `answers` are what the person wrote to the plan's questions.
    PlanApproved {
        steps: usize,
        answers: Vec<String>,
    },
    Answered {
        answer: String,
        confirmed: Vec<String>,
    },
    RecordingApproved,
    RecordingRejected(String),
    Saved,
}

impl AuthoringViewState {
    /// The timeline as the feed shows it:
    /// - an agent's text, steps and question group into its turn, which the person's answer or
    ///   a new phase ends;
    /// - a phase's divider shows once while the session stays in it, and none for how it ended,
    ///   which the end card says;
    /// - Crampet's steps outside a turn gather into one `Work` item;
    /// - what the Synthesiser pass changed is its own turn, before the draft it made.
    pub fn feed(&self) -> Vec<FeedItem> {
        let mut builder = FeedBuilder {
            agents: &self.agents,
            items: Vec::new(),
            turn: None,
            last_marker: None,
            plans: 0,
        };
        for entry in &self.timeline {
            builder.add(entry);
        }
        builder.finish()
    }
}

/// The Operator walks in turns, with the person's answers between them: each turn's number, by
/// its item's id.
pub fn operator_turns(feed: &[FeedItem]) -> HashMap<u64, usize> {
    let mut numbers = HashMap::new();
    for item in feed {
        if let FeedKind::Turn(turn) = &item.kind
            && turn.role == "operator"
        {
            numbers.insert(item.id, numbers.len() + 1);
        }
    }
    numbers
}

struct FeedBuilder<'a> {
    agents: &'a [Agent],
    items: Vec<FeedItem>,
    turn: Option<(u64, Turn)>,
    last_marker: Option<AuthoringState>,
    plans: usize,
}

impl FeedBuilder<'_> {
    #[expect(clippy::too_many_lines, reason = "one arm per timeline item")]
    fn add(&mut self, entry: &Entry) {
        match &entry.item {
            Item::Phase(phase) => {
                if phase.is_terminal() || Some(*phase) == self.last_marker {
                    return;
                }
                self.flush();
                // A divider with nothing under it gives way to the next one.
                if matches!(
                    self.items.last(),
                    Some(FeedItem {
                        kind: FeedKind::Marker(..),
                        ..
                    })
                ) {
                    self.items.pop();
                }
                self.last_marker = Some(*phase);
                self.items.push(FeedItem {
                    id: entry.id,
                    kind: FeedKind::Marker(*phase, entry.at),
                });
            }
            Item::PlanProposed(plan) => {
                self.flush();
                let block = Block::Plan {
                    plan: plan.clone(),
                    is_revision: self.plans > 0,
                };
                self.append(block, "planner", entry);
                self.plans += 1;
                self.flush();
            }
            Item::PlanRevisionRequested(feedback) => {
                self.note(Note::PlanSentBack(feedback.clone()), entry);
            }
            Item::PlanApproved(plan) => self.note(
                Note::PlanApproved {
                    steps: plan.intents.len(),
                    answers: plan
                        .questions
                        .iter()
                        .filter_map(|q| q.answer.clone())
                        .collect(),
                },
                entry,
            ),
            // A single-call role's turn opens with what it made (the plan, the review).
            Item::AgentStarted { role, .. }
                if [AgentRole::Planner, AgentRole::Synthesizer]
                    .iter()
                    .any(|single| single.as_str() == role) => {}
            Item::AgentStarted { role, model } => {
                // Each turn starts the agent again; only another agent ends the turn.
                if self.turn_role() != Some(role.as_str()) {
                    self.flush();
                    self.turn = Some((
                        entry.id,
                        Turn {
                            role: role.clone(),
                            model: Some(model.clone()),
                            blocks: Vec::new(),
                        },
                    ));
                }
            }
            Item::Said { role, text } => self.append(Block::Text(text.clone()), role, entry),
            Item::Action { action, screen } => self.step(
                FeedStep::Action {
                    action: action.clone(),
                    screen: screen.clone(),
                },
                entry,
            ),
            Item::StepMarked(intent) => self.step(FeedStep::StepMarked(intent.clone()), entry),
            Item::Question(question) => {
                let role = self.turn_role().unwrap_or("operator").to_owned();
                self.append(Block::Question(question.clone()), &role, entry);
            }
            Item::Answer { answer, confirmed } => self.note(
                Note::Answered {
                    answer: answer.clone(),
                    confirmed: confirmed.clone(),
                },
                entry,
            ),
            Item::RecordingFinished { summary } => {
                let role = self.turn_role().unwrap_or("operator").to_owned();
                let block = Block::Recording {
                    summary: summary.clone(),
                };
                self.append(block, &role, entry);
                self.flush();
            }
            Item::RecordingRejected(feedback) => {
                self.note(Note::RecordingRejected(feedback.clone()), entry);
            }
            Item::RecordingApproved => self.note(Note::RecordingApproved, entry),
            Item::Reviewed { review, is_dropped } => {
                self.flush();
                let block = Block::Review {
                    review: review.clone(),
                    is_dropped: *is_dropped,
                };
                self.append(block, "synthesizer", entry);
                self.flush();
            }
            Item::Draft { attempt } => self.step(FeedStep::Draft { attempt: *attempt }, entry),
            Item::Verified {
                attempt,
                verification,
            } => self.step(
                FeedStep::Verified {
                    attempt: *attempt,
                    verification: verification.clone(),
                },
                entry,
            ),
            Item::Log(level, message) => self.step(FeedStep::Log(*level, message.clone()), entry),
            // The end card shows where it went.
            Item::Saved(_) => self.note(Note::Saved, entry),
        }
    }

    fn finish(mut self) -> Vec<FeedItem> {
        self.flush();
        self.items
    }

    fn turn_role(&self) -> Option<&str> {
        self.turn.as_ref().map(|(_, turn)| turn.role.as_str())
    }

    fn note(&mut self, note: Note, entry: &Entry) {
        self.flush();
        self.items.push(FeedItem {
            id: entry.id,
            kind: FeedKind::Note(note),
        });
    }

    fn append(&mut self, block: Block, role: &str, entry: &Entry) {
        if self.turn_role() != Some(role) {
            self.flush();
            let model = self
                .agents
                .iter()
                .find(|a| a.role == role)
                .map(|a| a.model.clone());
            self.turn = Some((
                entry.id,
                Turn {
                    role: role.to_owned(),
                    model,
                    blocks: Vec::new(),
                },
            ));
        }
        if let Some((_, turn)) = &mut self.turn {
            turn.blocks.push(block);
        }
    }

    /// A step goes in the turn under way, or in the `Work` item after the last turn.
    fn step(&mut self, step: FeedStep, entry: &Entry) {
        if let Some((_, turn)) = &mut self.turn {
            if let Some(Block::Steps { steps, to, .. }) = turn.blocks.last_mut() {
                steps.push(step);
                *to = entry.at;
            } else {
                turn.blocks.push(Block::Steps {
                    steps: vec![step],
                    from: entry.at,
                    to: entry.at,
                });
            }
        } else if let Some(FeedItem {
            kind: FeedKind::Work(steps),
            ..
        }) = self.items.last_mut()
        {
            steps.push(step);
        } else {
            self.items.push(FeedItem {
                id: entry.id,
                kind: FeedKind::Work(vec![step]),
            });
        }
    }

    fn flush(&mut self) {
        if let Some((id, turn)) = self.turn.take() {
            self.items.push(FeedItem {
                id,
                kind: FeedKind::Turn(turn),
            });
        }
    }
}
