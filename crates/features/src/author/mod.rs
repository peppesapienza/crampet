//! `Features/Author` (#41, #316): a journey in words, then the session as a feed of the agents'
//! turns and the person's decisions, over one composer whose buttons are the replies
//! `crampet author`'s prompts send. The device runs on the toolbar's pick and shows in the
//! inspector.
//!
//! What Swift kept in the views' `@State` (the composer's words, the plan as the person edits it,
//! the screen shown larger) is [`Author`], kept by the window; its `.task(id:)`s are
//! [`ProjectWindow::sync_author`].

mod cards;
mod composer;
mod feed;
pub(crate) mod presentation;
mod review;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, ClickEvent, Context, Entity, Subscription, Task, WeakEntity, Window,
    div, px,
};

use crampet_agent_feed::{Checklist, ContextChip, Feed, FeedComposer, StatusChip};
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, HairlineDivider, Icon, InspectorRow, InspectorSection,
    Shortcut, Space, TextInput, TextStyle, Theme, TypeStyled, copyable_value,
};
use crampet_engine::AuthoringReply;
use crampet_engine::session_event::{AuthoringState, PlanRecord};
use crampet_primitives::{FlowId, SessionId};
use crampet_workspace::authoring::Saved;
use crampet_workspace::window::{ProjectWindowModel, Route};

use crate::window::ProjectWindow;
use crate::window::inputs::Field;
use cards::PlanEdit;
use composer::Mode;
use feed::Row;
use presentation::{context_line, dollars, plan_status, role_title, setup_line, status_title};

gpui::actions!(
    crampet,
    [
        /// ⌘↩: the Author screen's main action, Author on the start form or the card's own.
        Confirm,
    ]
);

/// The Author screen's state beside the window's model.
#[derive(Default)]
#[allow(
    clippy::option_option,
    reason = "off the screen, or on it with a value or none, as `onChange` compares"
)]
pub(crate) struct Author {
    /// The session followed, while the screen shows: `.task(id: authoring.session)`.
    follow_key: Option<SessionId>,
    follow_task: Option<Task<()>>,
    /// `.task(id: isMissingScreens ? lastSeq : -screens.count)`.
    screens_key: Option<(SessionId, bool, u64)>,
    screens_task: Option<Task<()>>,
    /// The saved flow at the last render, for `.onChange(of: state.saved)`.
    saved_seen: Option<Option<Saved>>,
    /// The plan `plan_edit` was made from: `.onChange(of: state.plan, initial: true)`.
    plan_for: Option<Option<PlanRecord>>,
    pub(crate) plan_edit: PlanEdit,
    /// The plan editor's inputs, in the order it draws them.
    pub(crate) step_inputs: Vec<(u64, Entity<TextInput>)>,
    pub(crate) answer_inputs: Vec<Entity<TextInput>>,
    /// The composer's words, as Swift's `@State reply`.
    pub(crate) reply: String,
    /// The session the feed shows; another one starts a new feed.
    feed_for: Option<SessionId>,
    feed: Option<Entity<Feed>>,
    feed_key: Option<FeedKey>,
    pub(crate) rows: Vec<Row>,
    /// Holds the composer the session waits on now; the feed docks it.
    slot: Option<Entity<ComposerSlot>>,
    composer: Option<(Mode, Entity<FeedComposer>, [Subscription; 2])>,
    /// The start form's composer, bound to the model's intent.
    start: Option<(Entity<FeedComposer>, [Subscription; 2])>,
    /// The screen a thumbnail shows larger, by its path.
    pub(crate) open_screen: Option<String>,
}

impl std::fmt::Debug for Author {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Author")
            .field("follow_key", &self.follow_key)
            .field("rows", &self.rows.len())
            .finish_non_exhaustive()
    }
}

/// What the feed's rows are made from: when it changes, they're made again.
#[derive(Debug, Clone, PartialEq)]
struct FeedKey {
    session: SessionId,
    last_seq: u64,
    phase: Option<AuthoringState>,
    screens: usize,
    is_replying: bool,
    stream_failure: bool,
}

/// The composer the feed docks: the one the session waits on now.
pub(crate) struct ComposerSlot(Option<AnyView>);

impl Render for ComposerSlot {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w_full().children(self.0.clone())
    }
}

/// A click that runs `action` on the window, from an element built away from its context.
pub(crate) fn on_window(
    window: &WeakEntity<ProjectWindow>,
    action: impl Fn(&mut ProjectWindow, &mut Context<ProjectWindow>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let window = window.clone();
    move |_, _, cx| {
        let _ = window.update(cx, |this, cx| action(this, cx));
    }
}

impl ProjectWindow {
    /// The Author screen's tasks, as its views' `.task(id:)` and `.onChange` start them.
    pub(crate) fn sync_author(&mut self, cx: &mut Context<Self>) {
        let shows = self.model.route() == Route::Author;
        let session = self.model.authoring.session().copied();
        // Leaving the screen stops following, not the session; coming back resumes after the last
        // entry applied.
        let follow = session.filter(|_| shows);
        if follow != self.author.follow_key {
            self.author.follow_key = follow;
            self.author.follow_task = follow.map(|_| {
                let step = self
                    .model
                    .authoring_step(crampet_workspace::authoring::AuthoringModel::begin_follow);
                self.run(Self::window_step(step), cx)
            });
        }
        let saved = shows.then(|| self.model.authoring.state().saved.clone());
        if let (Some(seen), Some(now)) = (&self.author.saved_seen, &saved)
            && seen != now
        {
            self.perform(ProjectWindowModel::begin_authored_flow_saved, cx);
        }
        self.author.saved_seen = saved;
        // The session's view: its plan edit, its words and its screens.
        let Some(session) = session.filter(|_| shows) else {
            self.author.plan_for = None;
            self.author.screens_key = None;
            self.author.screens_task = None;
            return;
        };
        let authoring = &self.model.authoring;
        let state = authoring.state();
        // Each screen logged is on disk by then; finding it is a read of the session's files,
        // again with each entry while one isn't found.
        let missing = authoring.is_missing_screens();
        let key = (
            session,
            missing,
            if missing {
                state.last_seq
            } else {
                state.screens.len() as u64
            },
        );
        if self.author.screens_key != Some(key) {
            self.author.screens_key = Some(key);
            let step = self
                .model
                .authoring_step(crampet_workspace::authoring::AuthoringModel::begin_find_screens);
            self.author.screens_task = Some(self.run(Self::window_step(step), cx));
        }
        let plan = self.model.authoring.state().plan.clone();
        if self.author.plan_for.as_ref() != Some(&plan) {
            self.author.plan_edit = plan.as_ref().map_or_default(PlanEdit::new);
            self.author.plan_for = Some(plan);
            self.inputs
                .forget(|field| matches!(field, Field::PlanStep(_) | Field::PlanAnswer(_)));
        }
        self.sync_plan_inputs(cx);
        self.sync_feed(session, cx);
    }

    /// The plan editor's inputs, made for each step and question it shows.
    pub(crate) fn sync_plan_inputs(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<u64> = self.author.plan_edit.steps.iter().map(|s| s.id).collect();
        self.author.step_inputs = ids
            .into_iter()
            .map(|id| (id, self.input(Field::PlanStep(id), cx)))
            .collect();
        let questions = self
            .model
            .authoring
            .state()
            .plan
            .as_ref()
            .map_or(0, |plan| plan.questions.len());
        self.author.answer_inputs = (0..questions)
            .map(|index| self.input(Field::PlanAnswer(index), cx))
            .collect();
    }

    /// The feed's rows, made again when the session moves, and given to the feed where they
    /// changed.
    fn sync_feed(&mut self, session: SessionId, cx: &mut Context<Self>) {
        let authoring = &self.model.authoring;
        let state = authoring.state();
        if self.author.feed_for != Some(session) {
            self.author.feed_for = Some(session);
            self.author.feed_key = None;
            self.author.rows.clear();
            self.author.reply.clear();
            self.author.open_screen = None;
            let slot = cx.new(|_| ComposerSlot(None));
            let feed = cx.new(|_| Feed::new().composer(slot.clone()));
            self.author.slot = Some(slot);
            self.author.feed = Some(feed);
            self.author.composer = None;
        }
        let key = FeedKey {
            session,
            last_seq: state.last_seq,
            phase: state.phase,
            screens: authoring.screens().len(),
            is_replying: authoring.is_replying(),
            stream_failure: authoring.stream_failure().is_some(),
        };
        if self.author.feed_key.as_ref() == Some(&key) {
            return;
        }
        self.author.feed_key = Some(key);
        let rows = feed::rows(authoring);
        let old = std::mem::replace(&mut self.author.rows, rows);
        let new = self.author.rows.clone();
        let Some(feed) = self.author.feed.clone() else {
            return;
        };
        let this = cx.weak_entity();
        feed.update(cx, |feed, cx| {
            if old.len() > new.len() {
                feed.set_items(
                    (0..new.len()).map(|ix| feed::builder(&this, ix)).collect(),
                    cx,
                );
                return;
            }
            for (ix, row) in new.iter().enumerate() {
                match old.get(ix) {
                    Some(old) if old == row => {}
                    Some(_) => feed.replace(ix, feed::item(&this, ix), cx),
                    None => feed.push(feed::item(&this, ix), cx),
                }
            }
        });
    }

    /// The Author screen: the start form, or the session.
    pub(crate) fn author_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.model.authoring.session().is_none() {
            return self.author_start(window, cx);
        }
        self.author.start = None;
        self.sync_composer(window, cx);
        let theme = cx.theme();
        let state = self.model.authoring.state();
        let checklist = presentation::checklist(state);
        let plan = if checklist.is_empty() {
            plan_status(state).map(|status| Checklist::status("plan", "Plan", status))
        } else {
            Some(Checklist::new("plan", "Plan", checklist))
        };
        div()
            .id("author")
            .key_context("Author")
            .on_action(cx.listener(|this, _: &Confirm, _, cx| this.confirm(cx)))
            .flex()
            .flex_col()
            .size_full()
            .min_w(px(560.))
            .min_h(px(420.))
            .bg(theme.canvas())
            .child(self.author_header(cx))
            .child(HairlineDivider)
            .when_some(plan, |screen, plan| {
                screen.child(plan).child(HairlineDivider)
            })
            .child(div().flex_1().min_h_0().children(self.author.feed.clone()))
            .into_any_element()
    }

    /// The journey on one line with its flow and environment, then the session's status, the
    /// model at work and the spend. The feed's markers say how long each phase took.
    fn author_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let authoring = &self.model.authoring;
        let state = authoring.state();
        // While an agent works the composer's Stop ends the session, and Discard while it waits
        // to save; the header's Cancel is for the other waits.
        let cancels = authoring.can_cancel()
            && state.awaits_reply()
            && state.phase != Some(AuthoringState::AwaitingSave);
        div()
            .flex()
            .items_center()
            .gap(Space::MD)
            .px(Space::XL)
            .py(Space::SM)
            .min_h(px(44.))
            // The journey keeps its width; the setup line gives way first.
            .child(
                div()
                    .min_w_0()
                    .flex_shrink(0.)
                    .max_w(px(420.))
                    .truncate()
                    .text_style(TextStyle::Headline)
                    .text_color(theme.ink())
                    .child(state.intent.clone().unwrap_or_else(|| "New Flow".into())),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_shrink(1.)
                    .truncate()
                    .code_style(TextStyle::Subheadline)
                    .text_color(theme.ink_subtle())
                    .child(setup_line(state)),
            )
            .child(div().flex_1().min_w(Space::MD))
            .child(StatusChip::new(
                status_title(state),
                presentation::status_tone(state),
            ))
            .children(context_line(state).map(ContextChip::new))
            .when(cancels, |header| {
                header.child(
                    Button::new("cancel-authoring", "Cancel")
                        .help(format!(
                            "Stop the session; nothing is saved ({})",
                            Shortcut::command('.').label()
                        ))
                        .kind(ButtonKind::Ghost)
                        .icon(Icon::X)
                        .icon_only()
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_authoring(cx))),
                )
            })
            .into_any_element()
    }

    /// ⌘↩: Author on the start form, else what the composer's primary button does now.
    pub(crate) fn confirm(&mut self, cx: &mut Context<Self>) {
        let authoring = &self.model.authoring;
        if authoring.session().is_none() {
            if authoring.can_start() {
                self.start_authoring(cx);
            }
            return;
        }
        let state = authoring.state();
        if authoring.is_replying() {
            return;
        }
        match state.phase {
            Some(AuthoringState::AwaitingPlanReview) => {
                if let Some(plan) = &state.plan
                    && self.author.plan_edit.can_approve(plan)
                {
                    let plan = self.author.plan_edit.applied(plan);
                    self.approve_plan(plan, cx);
                }
            }
            Some(AuthoringState::AwaitingReview) => {
                self.author_reply(AuthoringReply::ApproveRecording, cx);
            }
            Some(AuthoringState::AwaitingSave) => self.author_reply(AuthoringReply::Save, cx),
            Some(AuthoringState::Done | AuthoringState::Failed | AuthoringState::Cancelled) => {
                self.send_words(composer::start_another, cx);
            }
            _ => {}
        }
    }

    pub(crate) fn start_authoring(&mut self, cx: &mut Context<Self>) {
        self.perform(ProjectWindowModel::begin_start_authoring, cx);
    }

    pub(crate) fn author_reply(&mut self, reply: AuthoringReply, cx: &mut Context<Self>) {
        self.perform(|model| model.authoring_step(|a| a.begin_reply(reply)), cx);
    }

    pub(crate) fn approve_plan(&mut self, plan: PlanRecord, cx: &mut Context<Self>) {
        self.perform(|model| model.authoring_step(|a| a.begin_approve(plan)), cx);
    }

    pub(crate) fn cancel_authoring(&mut self, cx: &mut Context<Self>) {
        self.perform(ProjectWindowModel::begin_cancel_run, cx);
    }

    pub(crate) fn show_authored_flow(&mut self, cx: &mut Context<Self>) {
        self.perform(ProjectWindowModel::begin_show_authored_flow, cx);
    }

    pub(crate) fn run_authored_flow(&mut self, flow: FlowId, cx: &mut Context<Self>) {
        self.start_run(vec![flow], cx);
    }

    /// A new session for `intent`, from the composer of one that ended.
    pub(crate) fn start_another(&mut self, intent: String, cx: &mut Context<Self>) {
        self.model.new_flow();
        self.model.authoring.intent = intent;
        self.start_authoring(cx);
    }

    /// The authoring session beside its thread: the device first, beside the feed it acts out;
    /// the agents' spend under it.
    pub(crate) fn author_inspector_sections(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.model.authoring.session().is_none() {
            return Vec::new();
        }
        let is_over = self.model.authoring.state().is_over();
        let device = self.device_section(is_over, cx);
        vec![device, self.authoring_section(cx)]
    }

    /// `AuthoringInspectorSection`: the flow it saves, and each agent's model and spend.
    fn authoring_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let state = self.model.authoring.state().clone();
        let mut section = InspectorSection::new("Session");
        if let Some(flow) = &state.flow_id {
            let value = flow.to_string();
            let copied = self.is_copied(&value);
            let copy = value.clone();
            section = section.child(InspectorRow::new(
                "Flow",
                copyable_value(
                    "copy-authored-flow",
                    value.clone(),
                    value,
                    copied,
                    theme,
                    cx.listener(move |this, _, _, cx| this.copy(&copy, cx)),
                ),
            ));
        }
        section = section.child(InspectorRow::new(
            "Environment",
            state.environment.clone().unwrap_or_else(|| "None".into()),
        ));
        for agent in &state.agents {
            let turns = if agent.turns == 1 { "turn" } else { "turns" };
            section = section.child(InspectorRow::new(
                role_title(&agent.role),
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(Space::XXS)
                    .child(div().code().child(agent.model.clone()))
                    .child(div().text_color(theme.ink_subtle()).child(format!(
                        "{} {turns} · {}",
                        agent.turns,
                        dollars(agent.cost_usd)
                    ))),
            ));
        }
        let cost = state.cost_usd();
        if cost > 0. {
            section = section.child(InspectorRow::new("Spent", dollars(cost)));
        }
        div()
            .text_style(TextStyle::Callout)
            .child(section)
            .into_any_element()
    }
}

/// The words of a failure the Author screen shows: its message, then its hint after a blank line.
pub(crate) fn failure_message(state: &crampet_primitives::CrampetError) -> String {
    match &state.hint {
        Some(hint) => format!("{}\n\n{hint}", state.message),
        None => state.message.clone(),
    }
}

/// A theme's ink for a key hint on a button of `kind`.
pub(crate) fn hint_ink(kind: ButtonKind, theme: Theme) -> gpui::Hsla {
    match kind {
        ButtonKind::Primary => theme.primary_action_ink(),
        ButtonKind::Agent => theme.canvas(),
        _ => theme.ink(),
    }
}
