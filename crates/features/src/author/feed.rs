//! `AuthorFeedItems.swift` and `AuthorScreens.swift`: the session's feed as rows the agent feed
//! draws. Each row is made from the session when it moves and kept by the window; the feed's list
//! draws it from there, so a card's fields and buttons read the window as it is.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

use gpui::prelude::*;
use gpui::{
    Anchor, AnyElement, App, ElementId, FontWeight, ObjectFit, WeakEntity, Window, anchored,
    deferred, div, img, point, px,
};

use crampet_agent_feed::feed::FeedItem as FeedRow;
use crampet_agent_feed::{
    AgentMessage, FeedMarker, ReviewCard, Trace, TraceDetail, TraceDisclosure, TraceLine,
    TraceStatus, UserMessage, UserNote,
};
use crampet_design_system::code::yaml_syntax;
use crampet_design_system::components::device_frame::{CORNER_RADIUS_SHARE, DEFAULT_ASPECT_RATIO};
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, ColorToken, Icon, Radius, SelectableText, Space, StatusTone,
    Stroke, TextStyle, Tooltip, TypeStyled,
};
use crampet_engine::session_event::{TraceAction, TraceOutcome};
use crampet_execution::RunResultStatus;
use crampet_primitives::FlowId;
use crampet_workspace::authoring::{
    AuthoringModel, Block, FeedItem, FeedKind, FeedStep, Note, Turn, operator_turns,
};

use super::cards::{self, CardRow};
use super::presentation::{
    self, LiveWork, action_icon, action_note, action_status, action_title, agent, clock_since,
    counted, excerpt, lead, log_icon, log_status, marker_title, short_model, verdict,
};
use super::{on_window, review};
use crate::presentation::{brief, brief_ms};
use crate::window::ProjectWindow;

/// One row of the feed, with what it's drawn from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Row {
    Intent(String),
    StreamFailure(String),
    Item(Box<ItemRow>),
    /// What's under way, as its own message.
    Live(LiveWork),
    Card(Box<CardRow>),
}

/// An item of the session's feed, with the session's state it reads.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ItemRow {
    item: FeedItem,
    /// The Operator's turn number, which its header shows after the model.
    turn: Option<usize>,
    /// What's under way, drawn in the last item when it belongs there.
    live: Option<LiveWork>,
    /// The feed's last item, whose last block the card that waits may show instead.
    is_last: bool,
    awaits_reply: bool,
    started_at: Option<SystemTime>,
    flow_id: Option<FlowId>,
    draft_attempt: i64,
    draft: Option<String>,
    /// Where each picture of a screen is, by its path, and its width over its height; one not
    /// found yet shows as a placeholder.
    screens: HashMap<String, (PathBuf, f32)>,
}

/// The rows of `authoring`'s session: its intent, the feed, the live work and the card.
pub(crate) fn rows(authoring: &AuthoringModel) -> Vec<Row> {
    let state = authoring.state();
    let feed = state.feed();
    let live = presentation::live(state, feed.last().map(|item| &item.kind));
    let turns = operator_turns(&feed);
    let mut rows = Vec::new();
    if let Some(intent) = &state.intent {
        rows.push(Row::Intent(intent.clone()));
    }
    if let Some(failure) = authoring.stream_failure() {
        rows.push(Row::StreamFailure(failure.message.clone()));
    }
    let last = feed.last().map(|item| item.id);
    // Read once here, not each frame: a screenshot's shape is its header's.
    let screens: HashMap<String, (PathBuf, f32)> = authoring
        .screens()
        .iter()
        .map(|(path, file)| {
            let ratio = std::fs::read(file)
                .ok()
                .and_then(|bytes| crate::window::image_size(&bytes))
                .map_or(DEFAULT_ASPECT_RATIO, |(w, h)| w / h);
            (path.clone(), (file.clone(), ratio))
        })
        .collect();
    for item in &feed {
        let is_last = Some(item.id) == last;
        rows.push(Row::Item(Box::new(ItemRow {
            turn: turns.get(&item.id).copied(),
            live: live.clone().filter(|_| is_last),
            is_last,
            awaits_reply: state.awaits_reply(),
            started_at: state.started_at,
            flow_id: state.flow_id.clone(),
            draft_attempt: state.draft_attempt,
            draft: state.draft.as_ref().map(|draft| draft.text.clone()),
            screens: screens.clone(),
            item: item.clone(),
        })));
    }
    if let Some(live) = live.filter(|live| !live.in_turn) {
        rows.push(Row::Live(live));
    }
    if let Some(card) = CardRow::of(state, authoring.is_replying()) {
        rows.push(Row::Card(Box::new(card)));
    }
    rows
}

/// The feed's row at `ix`, drawn from the window's rows each time the list lays it out.
pub(crate) fn builder(this: &WeakEntity<ProjectWindow>, ix: usize) -> FeedRow {
    std::rc::Rc::new(item(this, ix))
}

pub(crate) fn item(
    this: &WeakEntity<ProjectWindow>,
    ix: usize,
) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
    let this = this.clone();
    move |window, cx| {
        let row = this
            .upgrade()
            .and_then(|window| window.read(cx).author.rows.get(ix).cloned());
        match row {
            // The id keeps each row's text selections apart.
            Some(row) => div()
                .id(("author-row", ix))
                .w_full()
                .child(draw(&row, &this, window, cx))
                .into_any_element(),
            None => div().into_any_element(),
        }
    }
}

fn draw(
    row: &Row,
    this: &WeakEntity<ProjectWindow>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    match row {
        Row::Intent(intent) => UserMessage::new(intent.clone()).into_any_element(),
        Row::StreamFailure(message) => ReviewCard::new("Can't read the log", Icon::TriangleAlert)
            .tone(StatusTone::Fail)
            .child(message.clone())
            .into_any_element(),
        Row::Item(item) => draw_item(item, this, cx),
        Row::Live(live) => AgentMessage::new(live.agent.clone())
            .child(Trace::new().child(running_line("live", live)))
            .into_any_element(),
        Row::Card(card) => cards::draw(card, this, window, cx),
    }
}

fn id(name: impl std::fmt::Display) -> ElementId {
    ElementId::Name(name.to_string().into())
}

fn running_line(key: &str, live: &LiveWork) -> TraceLine {
    TraceLine::new(id(format!("{key}-running")), Icon::Ellipsis, live.title)
        .status(TraceStatus::Running)
}

fn draw_item(row: &ItemRow, this: &WeakEntity<ProjectWindow>, cx: &App) -> AnyElement {
    let key = row.item.id;
    match &row.item.kind {
        FeedKind::Marker(phase, at) => {
            let marker = FeedMarker::new(marker_title(*phase));
            match row.started_at {
                Some(start) => marker.detail(clock_since(*at, start)),
                None => marker,
            }
            .into_any_element()
        }
        FeedKind::Note(note) => UserNote::new(note_text(note)).into_any_element(),
        FeedKind::Turn(turn) => {
            let mut message = AgentMessage::new(agent(&turn.role));
            if let Some(detail) = turn_detail(turn, row.turn) {
                message = message.detail(detail);
            }
            let count = turn.blocks.len();
            let running = row.live.as_ref().is_some_and(|live| live.in_turn);
            for (index, block) in turn.blocks.iter().enumerate() {
                let is_last = index + 1 == count;
                message = message.child(draw_block(
                    &format!("{key}-{index}"),
                    block,
                    row,
                    is_last && running,
                    is_last && row.is_last && row.awaits_reply,
                    this,
                    cx,
                ));
            }
            let ends_in_steps = matches!(turn.blocks.last(), Some(Block::Steps { .. }));
            if let Some(live) = row
                .live
                .as_ref()
                .filter(|live| live.in_turn && !ends_in_steps)
            {
                message = message.child(Trace::new().child(running_line(&key.to_string(), live)));
            }
            message.into_any_element()
        }
        FeedKind::Work(steps) => {
            let mut trace = Trace::new();
            for (index, step) in steps.iter().enumerate() {
                trace = trace.child(step_line(&format!("{key}-{index}"), step, row));
            }
            if let Some(live) = row.live.as_ref().filter(|live| live.in_turn) {
                trace = trace.child(running_line(&key.to_string(), live));
            }
            AgentMessage::new(presentation::crampet())
                .child(trace)
                .into_any_element()
        }
    }
}

/// `sonnet-5-5 · turn 2`.
fn turn_detail(turn: &Turn, number: Option<usize>) -> Option<String> {
    let parts: Vec<String> = [
        turn.model.as_deref().map(|m| short_model(m).to_owned()),
        number.map(|n| format!("turn {n}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn note_text(note: &Note) -> String {
    match note {
        Note::PlanSentBack(feedback) => format!("You sent the plan back: {feedback}"),
        Note::PlanApproved { steps, answers } => match answers.as_slice() {
            [] => format!("You approved the plan, {}", counted(*steps, "step")),
            [answer] => format!("You answered “{}” and approved the plan", excerpt(answer)),
            _ => format!(
                "You answered {} questions and approved the plan",
                answers.len()
            ),
        },
        Note::Answered { answer, confirmed } => {
            if confirmed.is_empty() {
                format!("You answered: {answer}")
            } else {
                format!("You allowed {} once", quoted(confirmed))
            }
        }
        Note::RecordingApproved => "You approved the walk".into(),
        Note::RecordingRejected(feedback) => format!("You sent the walk back: {feedback}"),
        Note::Saved => "You saved the flow".into(),
    }
}

/// `“Delete”, “Erase”`.
pub(crate) fn quoted(labels: &[String]) -> String {
    labels
        .iter()
        .map(|label| format!("“{label}”"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[allow(
    clippy::too_many_arguments,
    reason = "a block reads its item's row and where it sits in the turn"
)]
fn draw_block(
    key: &str,
    block: &Block,
    row: &ItemRow,
    is_running: bool,
    awaits_card: bool,
    this: &WeakEntity<ProjectWindow>,
    cx: &App,
) -> AnyElement {
    match block {
        Block::Text(text) => {
            SelectableText::new(id(format!("{key}-said")), text.clone()).into_any_element()
        }
        Block::Review { review, is_dropped } => {
            review::review(key, review, *is_dropped, cx).into_any_element()
        }
        Block::Question(question) => {
            if awaits_card {
                div().into_any_element()
            } else {
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(SelectableText::new(
                        id(format!("{key}-question")),
                        question.text.clone(),
                    ))
                    .into_any_element()
            }
        }
        // The walk's card lists its steps and checks, not what the Operator said of it.
        Block::Recording { summary } => {
            SelectableText::new(id(format!("{key}-summary-said")), summary.clone())
                .into_any_element()
        }
        Block::Plan { plan, is_revision } => {
            let title = if *is_revision {
                "Revised the plan"
            } else {
                "Proposed a plan"
            };
            let steps = counted(plan.intents.len(), "step");
            let line =
                TraceLine::new(id(format!("{key}-plan")), Icon::ListOrdered, title).detail(steps);
            let content = if awaits_card {
                line.into_any_element()
            } else {
                let theme = cx.theme();
                TraceDisclosure::new(id(format!("{key}-plan-disclosure")), line)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(Space::XXS)
                            .pb(Space::XS)
                            .text_style(TextStyle::Callout)
                            .text_color(theme.ink_muted())
                            .children(plan.intents.iter().enumerate().map(|(index, intent)| {
                                SelectableText::new(
                                    id(format!("{key}-intent-{index}")),
                                    format!("{}. {intent}", index + 1),
                                )
                            })),
                    )
                    .into_any_element()
            };
            Trace::new().child(content).into_any_element()
        }
        Block::Steps { steps, from, to } => {
            let mut trace = Trace::new();
            if steps.len() < 2 && !is_running {
                for (index, step) in steps.iter().enumerate() {
                    trace = trace.child(step_line(&format!("{key}-{index}"), step, row));
                }
            } else {
                let summary = steps_summary(key, steps, *from, *to, is_running);
                trace = trace.child(
                    TraceDisclosure::new(id(format!("{key}-steps")), summary)
                        .running(is_running)
                        .child(div().flex().flex_col().gap(Space::XXS).children(
                            steps.iter().enumerate().map(|(index, step)| {
                                step_line(&format!("{key}-{index}"), step, row)
                            }),
                        )),
                );
            }
            let pictures = screens(steps, &row.screens);
            if !pictures.is_empty() {
                trace = trace.child(screen_strip(key, pictures, this, cx));
            }
            trace.into_any_element()
        }
    }
}

/// `Worked for 9s · 4 actions · 1 blocked`, or `Working` while it runs.
fn steps_summary(
    key: &str,
    steps: &[FeedStep],
    from: SystemTime,
    to: SystemTime,
    is_running: bool,
) -> TraceLine {
    let actions: Vec<&TraceAction> = steps
        .iter()
        .filter_map(|step| match step {
            FeedStep::Action { action, .. } => Some(action),
            _ => None,
        })
        .collect();
    let refused = actions
        .iter()
        .filter(|a| a.outcome == TraceOutcome::Failed)
        .count();
    let blocked = if refused > 0 {
        format!(" · {refused} blocked")
    } else {
        String::new()
    };
    let counts = format!("{}{blocked}", counted(actions.len(), "action"));
    let seconds = to.duration_since(from).unwrap_or_default();
    let title = if is_running {
        "Working".to_owned()
    } else if seconds.as_secs_f64() < 1. {
        "Worked".to_owned()
    } else {
        format!("Worked for {}", brief(seconds))
    };
    TraceLine::new(id(format!("{key}-summary")), Icon::Wrench, title)
        .detail(counts)
        .status(if is_running {
            TraceStatus::Running
        } else {
            TraceStatus::Done
        })
}

/// An action as a line, what it acted on in code type.
fn action_line(id: ElementId, action: &TraceAction) -> TraceLine {
    let title = action_title(action);
    let line = TraceLine::new(id, action_icon(action), title.verb).status(action_status(action));
    match title.target {
        Some(target) => line.target(target),
        None => line,
    }
}

/// One step, as a trace line; one with more to read opens to it.
fn step_line(key: &str, step: &FeedStep, row: &ItemRow) -> AnyElement {
    match step {
        FeedStep::Action { action, .. } => {
            let mut line = action_line(id(key), action);
            if let Some(note) = action_note(action) {
                line = line.detail(note);
            }
            match &action.message {
                Some(message) if action.outcome == TraceOutcome::Failed => {
                    TraceDisclosure::new(id(format!("{key}-refusal")), line)
                        .child(detail(key, message))
                        .into_any_element()
                }
                _ => line.into_any_element(),
            }
        }
        FeedStep::StepMarked(intent) => {
            TraceLine::new(id(key), Icon::CircleCheckFilled, "Marked a step done")
                .detail(intent.clone())
                .tint(ColorToken::Pass)
                .into_any_element()
        }
        FeedStep::Log(level, message) => {
            let (title, is_cut) = lead(message);
            let line = TraceLine::new(id(key), log_icon(*level), title).status(log_status(*level));
            if is_cut {
                TraceDisclosure::new(id(format!("{key}-log")), line)
                    .child(detail(key, message))
                    .into_any_element()
            } else {
                line.into_any_element()
            }
        }
        FeedStep::Draft { attempt } => {
            let title = if *attempt > 1 {
                format!("Wrote draft {attempt}")
            } else {
                "Wrote the flow".into()
            };
            let mut line = TraceLine::new(id(key), Icon::FileText, title);
            if let Some(flow) = &row.flow_id {
                line = line.code_detail(flow.to_string());
            }
            match &row.draft {
                Some(draft) if *attempt == row.draft_attempt => {
                    TraceDisclosure::new(id(format!("{key}-draft")), line)
                        .child(TraceDetail::new().child(yaml(id(format!("{key}-yaml")), draft)))
                        .into_any_element()
                }
                _ => line.into_any_element(),
            }
        }
        FeedStep::Verified { verification, .. } => {
            let result = &verification.result;
            let (run, runs) = (verification.run, verification.runs);
            if result.status == RunResultStatus::Passed {
                TraceLine::new(
                    id(key),
                    Icon::BadgeCheckFilled,
                    format!("Run {run} of {runs} passed from a clean launch"),
                )
                .detail(brief_ms(result.duration_ms))
                .tint(ColorToken::Pass)
                .into_any_element()
            } else {
                let mut line = TraceLine::new(
                    id(key),
                    Icon::BadgeXFilled,
                    format!("Run {run} of {runs} failed from a clean launch"),
                )
                .status(TraceStatus::Failed);
                if let Some(at) = &result.stopped_at {
                    line = line.detail(format!("at {at}"));
                }
                TraceDisclosure::new(id(format!("{key}-verified")), line)
                    .child(detail(key, &verdict(verification)))
                    .into_any_element()
            }
        }
    }
}

/// A step's output, to select.
fn detail(key: &str, text: &str) -> TraceDetail {
    TraceDetail::new().child(SelectableText::new(
        id(format!("{key}-output")),
        text.to_owned(),
    ))
}

/// A flow's text in code type, its YAML coloured.
pub(crate) fn yaml(id: ElementId, text: &str) -> impl IntoElement + use<> {
    YamlText(id, text.to_owned())
}

#[derive(IntoElement)]
struct YamlText(ElementId, String);

impl RenderOnce for YamlText {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let highlights = yaml_syntax::highlights(&self.1, &theme);
        div()
            .w_full()
            .code()
            .child(SelectableText::new(self.0, self.1).highlights(highlights))
    }
}

/// One action's picture of the screen it left: where to find it and what to call it.
#[derive(Debug, Clone)]
struct ActionScreen {
    path: String,
    file: Option<(PathBuf, f32)>,
    action: TraceAction,
}

/// The pictures of the screens these steps' actions left, in order.
fn screens(steps: &[FeedStep], found: &HashMap<String, (PathBuf, f32)>) -> Vec<ActionScreen> {
    steps
        .iter()
        .filter_map(|step| match step {
            FeedStep::Action {
                action,
                screen: Some(screen),
            } => Some(ActionScreen {
                path: screen.clone(),
                file: found.get(screen).cloned(),
                action: action.clone(),
            }),
            _ => None,
        })
        .collect()
}

const THUMBNAIL_WIDTH: f32 = 64.;
const DETAIL_WIDTH: f32 = 300.;

/// The screens a run of steps left, as a row of thumbnails under them; each opens larger.
fn screen_strip(
    key: &str,
    screens: Vec<ActionScreen>,
    this: &WeakEntity<ProjectWindow>,
    cx: &App,
) -> AnyElement {
    let open = this
        .upgrade()
        .and_then(|window| window.read(cx).author.open_screen.clone());
    div()
        .id(id(format!("{key}-screens")))
        .overflow_x_scroll()
        .pb(Space::XS)
        .child(
            div()
                .flex()
                .items_start()
                .gap(Space::SM)
                .py(Space::XXS)
                .children(screens.into_iter().map(|screen| {
                    let is_open = open.as_deref() == Some(screen.path.as_str());
                    thumbnail(&screen, is_open, this, cx)
                })),
        )
        .into_any_element()
}

fn thumbnail(
    screen: &ActionScreen,
    is_open: bool,
    this: &WeakEntity<ProjectWindow>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let path = screen.path.clone();
    let toggle = on_window(this, move |window, cx| {
        window.author.open_screen = if window.author.open_screen.as_deref() == Some(path.as_str()) {
            None
        } else {
            Some(path.clone())
        };
        cx.notify();
    });
    let weak = this.clone();
    let close = move |_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut App| {
        let _ = weak.update(cx, |window, cx| {
            window.author.open_screen = None;
            cx.notify();
        });
    };
    div()
        .relative()
        .flex_none()
        .child(
            div()
                .id(id(format!("thumbnail-{}", screen.path)))
                .cursor_pointer()
                .on_click(toggle)
                .tooltip(Tooltip::text(format!(
                    "After: {}. Click to enlarge.",
                    action_title(&screen.action).plain()
                )))
                .child(picture(screen.file.as_ref(), THUMBNAIL_WIDTH, cx)),
        )
        .when(is_open, |thumb| {
            thumb.child(
                deferred(
                    anchored()
                        .anchor(Anchor::TopLeft)
                        .offset(point(px(THUMBNAIL_WIDTH + 8.), px(0.)))
                        .child(
                            div()
                                .id("screen-detail")
                                .occlude()
                                .p(Space::LG)
                                .rounded(Radius::GROUP)
                                .border(Stroke::HAIRLINE)
                                .border_color(theme.hairline_strong())
                                .bg(theme.raised())
                                .shadow_lg()
                                .on_mouse_down_out(close)
                                .child(screen_detail(screen, cx)),
                        ),
                )
                .with_priority(2),
            )
        })
        .into_any_element()
}

/// A screen at a size to read, with the action that left it.
fn screen_detail(screen: &ActionScreen, cx: &App) -> AnyElement {
    let action = &screen.action;
    let mut line = action_line("screen-detail-action".into(), action);
    if let Some(note) = action_note(action) {
        line = line.detail(note);
    }
    div()
        .flex()
        .flex_col()
        .gap(Space::MD)
        .w(px(DETAIL_WIDTH))
        .child(line)
        .child(picture(screen.file.as_ref(), DETAIL_WIDTH, cx))
        .when_some(screen.file.clone(), |detail, (file, _)| {
            let reveal = file.clone();
            detail.child(
                div()
                    .flex()
                    .gap(Space::SM)
                    .child(
                        Button::new("open-screen", "Open")
                            .kind(ButtonKind::Secondary)
                            .icon(Icon::SquareArrowOutUpRight)
                            .on_click(move |_, _, cx| cx.open_with_system(&file)),
                    )
                    .child(
                        Button::new("reveal-screen", "Show in Finder")
                            .kind(ButtonKind::Secondary)
                            .icon(Icon::Folder)
                            .on_click(move |_, _, cx| cx.reveal_path(&reveal)),
                    ),
            )
        })
        .into_any_element()
}

/// A screen's picture, or the glass's shape until its file is found.
fn picture(file: Option<&(PathBuf, f32)>, width: f32, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let size = px(width);
    let Some((file, ratio)) = file else {
        return div()
            .flex_none()
            .w(size)
            .h(size / DEFAULT_ASPECT_RATIO)
            .rounded(Radius::CONTROL)
            .bg(theme.raised())
            .into_any_element();
    };
    // `EvidenceImage`: the screenshot in the glass's shape, under a hairline.
    let radius = size * CORNER_RADIUS_SHARE;
    div()
        .relative()
        .flex_none()
        .w(size)
        .h(size / *ratio)
        .rounded(radius)
        .overflow_hidden()
        .bg(theme.raised())
        .child(img(file.clone()).size_full().object_fit(ObjectFit::Fill))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(radius)
                .border(Stroke::HAIRLINE)
                .border_color(theme.hairline_strong()),
        )
        .into_any_element()
}
