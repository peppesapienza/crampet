//! What the session waits on at the feed's end, or how it ended. The replies
//! with words go through the composer; the card holds what's only the card's: the plan's fields,
//! Allow Once.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui::prelude::*;
use gpui::{AnyElement, App, FontWeight, WeakEntity, Window, div, px};

use crampet_agent_feed::ReviewCard;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, Icon, SelectableText, Space, StatusDot, StatusTone, TextStyle,
    TypeStyled,
};
use crampet_engine::AuthoringReply;
use crampet_engine::session_event::{AuthoringState, PlanRecord};
use crampet_execution::RunResultStatus;
use crampet_primitives::{CrampetError, FlowId};
use crampet_workspace::authoring::{AuthoringViewState, Question, Recording, Saved, Verification};

use super::feed::quoted;
use super::on_window;
use super::presentation::verdict;
use crate::window::ProjectWindow;

/// A plan step's identity, so editing one keeps its field.
static NEXT_STEP: AtomicU64 = AtomicU64::new(0);

/// One of the plan's steps as the person edits it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlanStep {
    pub(crate) id: u64,
    pub(crate) text: String,
}

impl PlanStep {
    fn new(text: String) -> Self {
        Self {
            id: NEXT_STEP.fetch_add(1, Ordering::Relaxed),
            text,
        }
    }
}

/// The plan as the person edits it in review: its steps and the answers to its questions. The
/// composer approves it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PlanEdit {
    pub(crate) steps: Vec<PlanStep>,
    pub(crate) answers: HashMap<String, String>,
}

impl PlanEdit {
    pub(crate) fn new(plan: &PlanRecord) -> Self {
        let mut answers = HashMap::new();
        for question in &plan.questions {
            if let Some(answer) = &question.answer {
                answers
                    .entry(question.text.clone())
                    .or_insert_with(|| answer.clone());
            }
        }
        Self {
            steps: plan.intents.iter().cloned().map(PlanStep::new).collect(),
            answers,
        }
    }

    /// `plan` with these steps and answers: what `approve` sends as the edit (D52).
    pub(crate) fn applied(&self, plan: &PlanRecord) -> PlanRecord {
        let answers: HashMap<String, String> = self
            .answers
            .iter()
            .filter(|(_, answer)| !answer.trim().is_empty())
            .map(|(question, answer)| (question.clone(), answer.trim().to_owned()))
            .collect();
        let answered = plan.answering(&answers);
        PlanRecord {
            intents: self
                .steps
                .iter()
                .map(|step| step.text.trim().to_owned())
                .filter(|text| !text.is_empty())
                .collect(),
            questions: answered.questions,
            ..plan.clone()
        }
    }

    /// The session refuses an approval with a question unanswered, or with no steps.
    pub(crate) fn can_approve(&self, plan: &PlanRecord) -> bool {
        let edited = self.applied(plan);
        !edited.intents.is_empty() && edited.questions.iter().all(|q| q.answer.is_some())
    }

    pub(crate) fn unanswered(&self, plan: &PlanRecord) -> usize {
        self.applied(plan)
            .questions
            .iter()
            .filter(|q| q.answer.is_none())
            .count()
    }

    pub(crate) fn add_step(&mut self) {
        self.steps.push(PlanStep::new(String::new()));
    }

    pub(crate) fn move_up(&mut self, index: usize) {
        if index > 0 && index < self.steps.len() {
            self.steps.swap(index, index - 1);
        }
    }

    pub(crate) fn remove(&mut self, index: usize) {
        if index < self.steps.len() {
            self.steps.remove(index);
        }
    }
}

/// What the card shows, from the session's state.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CardRow {
    PlanReview {
        plan: PlanRecord,
    },
    Question {
        question: Question,
        is_busy: bool,
    },
    WalkReview(Recording),
    Save {
        verification: Option<Verification>,
        flow: Option<FlowId>,
    },
    Saved(Saved),
    Failed(Option<CrampetError>),
    Cancelled,
}

impl CardRow {
    pub(crate) fn of(state: &AuthoringViewState, is_busy: bool) -> Option<Self> {
        Some(match state.phase? {
            AuthoringState::AwaitingPlanReview => Self::PlanReview {
                plan: state.plan.clone()?,
            },
            AuthoringState::NeedsInput => Self::Question {
                question: state.question.clone()?,
                is_busy,
            },
            AuthoringState::AwaitingReview => Self::WalkReview(state.recording.clone()?),
            AuthoringState::AwaitingSave => Self::Save {
                verification: state.verification.clone(),
                flow: state.flow_id.clone(),
            },
            AuthoringState::Done => Self::Saved(state.saved.clone()?),
            AuthoringState::Failed => Self::Failed(state.error.clone()),
            AuthoringState::Cancelled => Self::Cancelled,
            AuthoringState::Planning
            | AuthoringState::Preparing
            | AuthoringState::Exploring
            | AuthoringState::Synthesizing
            | AuthoringState::Verifying => return None,
        })
    }
}

fn callout(text: impl Into<gpui::SharedString>, cx: &App) -> gpui::Div {
    div()
        .text_style(TextStyle::Callout)
        .text_color(cx.theme().ink_muted())
        .child(text.into())
}

pub(crate) fn draw(
    card: &CardRow,
    this: &WeakEntity<ProjectWindow>,
    _: &mut Window,
    cx: &mut App,
) -> AnyElement {
    match card {
        CardRow::PlanReview { plan } => {
            ReviewCard::new("Plan · waiting for you", Icon::ListOrdered)
                .child(plan_editor(plan, this, cx))
                .into_any_element()
        }
        CardRow::Question { question, is_busy } => question_card(question, *is_busy, this),
        CardRow::WalkReview(recording) => walk_review(recording, cx),
        CardRow::Save { verification, flow } => {
            let mut card = ReviewCard::new("Save the flow", Icon::Download);
            if let Some(verification) = verification {
                let tone = if verification.result.status == RunResultStatus::Passed {
                    StatusTone::Pass
                } else {
                    StatusTone::Fail
                };
                card = card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .child(StatusDot::new("verdict", tone))
                        .child(verdict(verification)),
                );
            }
            if let Some(flow) = flow {
                card = card.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(4.))
                        .text_style(TextStyle::Callout)
                        .text_color(cx.theme().ink_muted())
                        .child("Saving adds")
                        .child(div().code().child(flow.to_string()))
                        .child("to the project's flows."),
                );
            }
            card.into_any_element()
        }
        CardRow::Saved(saved) => {
            let flow = saved.flow_id.clone();
            ReviewCard::new("Saved", Icon::CircleCheck)
                .tone(StatusTone::Pass)
                .child(div().code().child(SelectableText::new(
                    "saved-path",
                    format!(".crampet/flows/{}", saved.path),
                )))
                .action(
                    Button::new("show-in-flows", "Show in Flows")
                        .kind(ButtonKind::Secondary)
                        .on_click(on_window(
                            this,
                            super::super::window::ProjectWindow::show_authored_flow,
                        )),
                )
                .action(
                    Button::new("run-it-now", "Run It Now")
                        .kind(ButtonKind::Secondary)
                        .on_click(on_window(this, move |window, cx| {
                            window.run_authored_flow(flow.clone(), cx);
                        })),
                )
                .into_any_element()
        }
        CardRow::Failed(error) => {
            let message = error.as_ref().map_or_else(
                || "It stopped without saying why.".to_owned(),
                |e| e.message.clone(),
            );
            ReviewCard::new("The session failed", Icon::OctagonX)
                .tone(StatusTone::Fail)
                .child(div().child(SelectableText::new("session-failure", message)))
                .children(
                    error
                        .as_ref()
                        .and_then(|e| e.hint.clone())
                        .map(|hint| callout(hint, cx)),
                )
                .into_any_element()
        }
        CardRow::Cancelled => ReviewCard::new("Cancelled", Icon::CircleX)
            .tone(StatusTone::Neutral)
            .child(
                div()
                    .text_color(cx.theme().ink_muted())
                    .child("Nothing was saved."),
            )
            .into_any_element(),
    }
}

/// The plan's steps to edit, move and remove, and its questions to answer; the flows it runs
/// first and the values it needs above them.
#[expect(
    clippy::too_many_lines,
    reason = "the editor's three parts, in one view"
)]
fn plan_editor(plan: &PlanRecord, this: &WeakEntity<ProjectWindow>, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (steps, answers) = this.upgrade().map_or_default(|window| {
        let author = &window.read(cx).author;
        (author.step_inputs.clone(), author.answer_inputs.clone())
    });
    let values: Vec<String> = plan.vars.iter().chain(&plan.secrets).cloned().collect();
    let names = |title: &'static str, names: Vec<String>| {
        div()
            .flex()
            .gap(Space::XS)
            .text_style(TextStyle::Callout)
            .child(div().text_color(theme.ink_subtle()).child(title))
            .child(
                div()
                    .code()
                    .text_color(theme.ink_muted())
                    .child(names.join(", ")),
            )
    };
    let count = steps.len();
    let rows = steps.into_iter().enumerate().map(|(index, (_, input))| {
        div()
            .flex()
            .items_center()
            .gap(Space::SM)
            .child(
                div()
                    .min_w(Space::LG)
                    .flex()
                    .justify_end()
                    .text_color(theme.ink_subtle())
                    .child(format!("{}.", index + 1)),
            )
            .child(div().flex_1().min_w_0().child(input))
            .child(
                Button::new(("move-up", index), "Move Up")
                    .kind(ButtonKind::Ghost)
                    .icon(Icon::ArrowUp)
                    .icon_only()
                    .disabled(index == 0)
                    .on_click(on_window(this, move |window, cx| {
                        window.author.plan_edit.move_up(index);
                        window.sync_plan_inputs(cx);
                        cx.notify();
                    })),
            )
            .child(
                Button::new(("remove-step", index), "Remove Step")
                    .kind(ButtonKind::Ghost)
                    .icon(Icon::CircleMinus)
                    .icon_only()
                    .disabled(count == 1)
                    .on_click(on_window(this, move |window, cx| {
                        window.author.plan_edit.remove(index);
                        window.sync_plan_inputs(cx);
                        cx.notify();
                    })),
            )
    });
    let questions = plan.questions.iter().zip(answers).map(|(question, input)| {
        div()
            .flex()
            .flex_col()
            .gap(Space::XS)
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(question.text.clone()),
            )
            .child(input)
    });
    div()
        .flex()
        .flex_col()
        .gap(Space::MD)
        .when(
            !plan.reused_flows.is_empty() || !values.is_empty(),
            |editor| {
                editor.child(
                    div()
                        .flex()
                        .gap(Space::MD)
                        .when(!plan.reused_flows.is_empty(), |line| {
                            line.child(names(
                                "Runs first",
                                plan.reused_flows.iter().map(ToString::to_string).collect(),
                            ))
                        })
                        .when(!values.is_empty(), |line| {
                            line.child(names("Needs", values.clone()))
                        }),
                )
            },
        )
        .child(
            div().flex().flex_col().gap(Space::SM).children(rows).child(
                div().flex().child(
                    Button::new("add-step", "Add Step")
                        .kind(ButtonKind::Ghost)
                        .icon(Icon::Plus)
                        .on_click(on_window(this, |window, cx| {
                            window.author.plan_edit.add_step();
                            window.sync_plan_inputs(cx);
                            cx.notify();
                        })),
                ),
            ),
        )
        .children(questions)
        .into_any_element()
}

/// The Operator's question; one that names dangerous labels can be allowed here, once.
fn question_card(
    question: &Question,
    is_busy: bool,
    this: &WeakEntity<ProjectWindow>,
) -> AnyElement {
    if question.confirms.is_empty() {
        return ReviewCard::new("The Operator asks", Icon::MessageCircleQuestion)
            .child(SelectableText::new("question", question.text.clone()))
            .into_any_element();
    }
    let warning = format!(
        "{} is marked dangerous in this project. Allowing it lets the Operator do it once.",
        quoted(&question.confirms)
    );
    ReviewCard::new("The Operator needs your OK", Icon::ShieldCheck)
        .child(SelectableText::new("question", question.text.clone()))
        .child(Warning(warning))
        // No keyboard shortcut: allowing a dangerous action takes a deliberate click.
        .action(
            Button::new("allow-once", "Allow Once")
                .kind(ButtonKind::Primary)
                .icon(Icon::ShieldCheck)
                .disabled(is_busy)
                .on_click(on_window(this, |window, cx| {
                    window.author_reply(AuthoringReply::allow_once(), cx);
                })),
        )
        .action(
            Button::new("dont-allow", "Don't Allow")
                .kind(ButtonKind::Secondary)
                .help("Tell the Operator no, with what you typed as the reason")
                .disabled(is_busy)
                .on_click(on_window(this, |window, cx| {
                    // What the person typed is the reason.
                    let reason = window.author.reply.clone();
                    window.clear_reply(cx);
                    window.author_reply(AuthoringReply::decline(Some(&reason)), cx);
                })),
        )
        .into_any_element()
}

#[derive(IntoElement)]
struct Warning(String);

impl RenderOnce for Warning {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        callout(self.0, cx)
    }
}

/// The walk to approve: the steps the Operator marked and the checks it proposes. What it said it
/// did is its turn's last line, just above.
fn walk_review(recording: &Recording, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let empty = recording.steps.is_empty() && recording.assertions.is_empty();
    let label = |icon: Icon, color: gpui::Hsla, text: String| {
        div()
            .flex()
            .items_center()
            .gap(Space::SM)
            .child(icon.image().size(px(14.)).color(color))
            .child(text)
    };
    ReviewCard::new("Review the walk", Icon::Film)
        .when(empty, |card| {
            card.child(
                div()
                    .text_color(theme.ink_muted())
                    .child("The Operator marked no steps and proposed no checks."),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(Space::XS)
                .children(recording.steps.iter().enumerate().map(|(index, step)| {
                    label(
                        Icon::CircleCheckFilled,
                        theme.pass(),
                        format!("Step {} · {step}", index + 1),
                    )
                }))
                .children(
                    recording
                        .assertions
                        .iter()
                        .map(|check| label(Icon::Eye, theme.glacier(), format!("Check · {check}"))),
                ),
        )
        .child(
            div()
                .text_style(TextStyle::Callout)
                .text_color(theme.ink_subtle())
                .child(
                    "Approving writes the flow from this walk. Sending it back walks again from \
                     a clean launch, with what you write below.",
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crampet_engine::session_event::PlanQuestion;

    fn plan() -> PlanRecord {
        PlanRecord {
            intents: vec!["Open Settings".into(), "Turn on dark mode".into()],
            reused_flows: Vec::new(),
            vars: Vec::new(),
            secrets: Vec::new(),
            questions: vec![PlanQuestion {
                text: "Which account?".into(),
                answer: None,
            }],
        }
    }

    #[test]
    fn a_plan_with_a_question_unanswered_cant_be_approved() {
        // Given a plan with a question
        let plan = plan();
        let mut edit = PlanEdit::new(&plan);

        // Then it can't be approved
        assert!(!edit.can_approve(&plan));
        assert_eq!(edit.unanswered(&plan), 1);

        // When it's answered with spaces
        edit.answers.insert("Which account?".into(), "  ".into());

        // Then still not
        assert!(!edit.can_approve(&plan));

        // When it's answered in words
        edit.answers
            .insert("Which account?".into(), " The default one ".into());

        // Then it can, with the answer trimmed
        assert!(edit.can_approve(&plan));
        assert_eq!(
            edit.applied(&plan).questions[0].answer.as_deref(),
            Some("The default one")
        );
    }

    #[test]
    fn the_edit_drops_empty_steps_and_moved_steps_keep_their_identity() {
        // Given an edit of a two-step plan
        let plan = plan();
        let mut edit = PlanEdit::new(&plan);
        let ids: Vec<u64> = edit.steps.iter().map(|s| s.id).collect();

        // When an empty step is added and the second moved up
        edit.add_step();
        edit.move_up(1);

        // Then the steps apply in order without the empty one, each keeping its id
        let applied = edit.applied(&plan);
        assert_eq!(applied.intents, ["Turn on dark mode", "Open Settings"]);
        assert_eq!((edit.steps[0].id, edit.steps[1].id), (ids[1], ids[0]));

        // When / Then a plan with no words left can't be approved
        edit.steps.iter_mut().for_each(|step| step.text.clear());
        assert!(!edit.can_approve(&plan));
    }
}
