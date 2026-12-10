//! `AuthorComposer.swift` and `AuthorStart`: the session's one composer, whose prompt and buttons
//! follow what the session waits on, each button the reply `crampet author`'s prompt sends. While
//! an agent works it's closed and stops the session; once the session ends it starts the next
//! one. Before a session, the start form's composer holds the journey.

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Entity, Subscription, WeakEntity, Window, div};

use crampet_agent_feed::feed::COLUMN_WIDTH;
use crampet_agent_feed::{FeedComposer, FeedComposerEvent, StopButton};
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, Icon, Key, KeyHint, MenuItem, Modifiers, Shortcut, Space,
    TextInput, TextInputEvent, TextStyle, TypeStyled,
};
use crampet_engine::AuthoringReply;
use crampet_engine::session_event::AuthoringState;

use super::presentation::{self, counted};
use super::{hint_ink, on_window};
use crate::window::{Menu, ProjectWindow};

/// What the composer is for now; another one makes a new composer, keeping the words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mode {
    PlanReview,
    Question,
    WalkReview,
    Save,
    Ended,
    /// Closed while an agent works, its prompt saying what's under way.
    Working(String),
}

impl Mode {
    fn of(window: &ProjectWindow) -> Option<Self> {
        let state = window.model.authoring.state();
        Some(match state.phase {
            Some(AuthoringState::AwaitingPlanReview) => {
                state.plan.as_ref()?;
                Self::PlanReview
            }
            Some(AuthoringState::NeedsInput) => Self::Question,
            Some(AuthoringState::AwaitingReview) => Self::WalkReview,
            Some(AuthoringState::AwaitingSave) => Self::Save,
            Some(AuthoringState::Done | AuthoringState::Failed | AuthoringState::Cancelled) => {
                Self::Ended
            }
            None
            | Some(
                AuthoringState::Planning
                | AuthoringState::Preparing
                | AuthoringState::Exploring
                | AuthoringState::Synthesizing
                | AuthoringState::Verifying,
            ) => {
                let feed = state.feed();
                let title = presentation::live(state, feed.last().map(|item| &item.kind))
                    .map_or("Working", |live| live.title);
                Self::Working(format!("{title}…"))
            }
        })
    }

    fn prompt(&self) -> String {
        match self {
            Self::PlanReview => "Ask for changes to the plan…".into(),
            Self::Question => "Reply to the Operator…".into(),
            Self::WalkReview => "What should it do differently?".into(),
            Self::Save => "Save the verified flow, or discard it".into(),
            Self::Ended => "Describe another journey…".into(),
            Self::Working(prompt) => prompt.clone(),
        }
    }

    fn is_editable(&self) -> bool {
        !matches!(self, Self::Save | Self::Working(_))
    }
}

/// ⌘↩.
pub(crate) fn command_return() -> Shortcut {
    Shortcut::new(
        Key::Return,
        Modifiers {
            command: true,
            ..Modifiers::default()
        },
    )
}

/// Return in the field with `words`: Author on the start form.
pub(crate) fn start_another(
    window: &mut ProjectWindow,
    words: String,
    cx: &mut Context<ProjectWindow>,
) {
    window.start_another(words, cx);
}

fn revise(window: &mut ProjectWindow, words: String, cx: &mut Context<ProjectWindow>) {
    window.author_reply(AuthoringReply::RevisePlan { feedback: words }, cx);
}

fn answer(window: &mut ProjectWindow, words: String, cx: &mut Context<ProjectWindow>) {
    window.author_reply(
        AuthoringReply::Answer {
            answer: words,
            confirming: false,
        },
        cx,
    );
}

fn reject(window: &mut ProjectWindow, words: String, cx: &mut Context<ProjectWindow>) {
    window.author_reply(AuthoringReply::RejectRecording { feedback: words }, cx);
}

type Send = fn(&mut ProjectWindow, String, &mut Context<ProjectWindow>);

impl ProjectWindow {
    /// Makes the composer for what the session waits on now, when that changed.
    pub(super) fn sync_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = Mode::of(self);
        let current = self.author.composer.as_ref().map(|(mode, ..)| mode.clone());
        if mode == current {
            return;
        }
        let composer = mode.map(|mode| {
            let composer = self.make_composer(&mode, window, cx);
            (mode, composer.0, composer.1)
        });
        let view = composer
            .as_ref()
            .map(|(_, composer, _)| composer.clone().into());
        self.author.composer = composer;
        if let Some(slot) = &self.author.slot {
            slot.update(cx, |slot, cx| {
                slot.0 = view;
                cx.notify();
            });
        }
    }

    fn make_composer(
        &mut self,
        mode: &Mode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<FeedComposer>, [Subscription; 2]) {
        let this = cx.weak_entity();
        let composer = cx.new(|cx| {
            let composer = FeedComposer::new(mode.prompt(), window, cx);
            with_slots(composer, mode, &this)
        });
        let reply = self.author.reply.clone();
        let editable = mode.is_editable();
        composer.update(cx, |composer, cx| {
            composer.set_text(&reply, cx);
            if !editable {
                composer.set_editable(false, window, cx);
            }
        });
        let input = composer.read(cx).input().clone();
        let typed = cx.subscribe(&input, |this, input: Entity<TextInput>, event, cx| {
            if *event == TextInputEvent::Changed {
                input.read(cx).text().clone_into(&mut this.author.reply);
                cx.notify();
            }
        });
        let submitted = cx.subscribe(&composer, |this, _, event, cx| {
            let FeedComposerEvent::Submitted(_) = event;
            this.submit_reply(cx);
        });
        (composer, [typed, submitted])
    }

    /// Return in the field: what the session's composer sends words as now.
    fn submit_reply(&mut self, cx: &mut Context<Self>) {
        let send: Send = match self.model.authoring.state().phase {
            Some(AuthoringState::AwaitingPlanReview) => revise,
            Some(AuthoringState::NeedsInput) => answer,
            Some(AuthoringState::AwaitingReview) => reject,
            Some(AuthoringState::Done | AuthoringState::Failed | AuthoringState::Cancelled) => {
                start_another
            }
            _ => return,
        };
        self.send_words(send, cx);
    }

    /// Sends the composer's words, if any, and clears it.
    pub(super) fn send_words(&mut self, send: Send, cx: &mut Context<Self>) {
        let words = self.author.reply.trim().to_owned();
        if words.is_empty() || self.model.authoring.is_replying() {
            return;
        }
        self.clear_reply(cx);
        send(self, words, cx);
    }

    pub(super) fn clear_reply(&mut self, cx: &mut Context<Self>) {
        self.author.reply.clear();
        if let Some((_, composer, _)) = &self.author.composer {
            composer.update(cx, |composer, cx| composer.set_text("", cx));
        }
    }

    /// `AuthorStart`: a new flow, the journey in the composer and the environment beside it; the
    /// device is the toolbar's, as a run's.
    pub(super) fn author_start(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.author.composer = None;
        let composer = if let Some((composer, _)) = &self.author.start {
            composer.clone()
        } else {
            let (composer, subscriptions) = Self::make_start_composer(window, cx);
            self.author.start = Some((composer.clone(), subscriptions));
            composer
        };
        let intent = self.model.authoring.intent.clone();
        if composer.read(cx).text(cx) != intent {
            composer.update(cx, |composer, cx| composer.set_text(&intent, cx));
        }
        let theme = cx.theme();
        div()
            .id("author-start")
            .key_context("Author")
            .on_action(cx.listener(|this, _: &super::Confirm, _, cx| this.confirm(cx)))
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .px(Space::XL)
            .bg(theme.canvas())
            // Swift's `Spacer()` above and two below.
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::LG)
                    .w_full()
                    .max_w(COLUMN_WIDTH)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(Space::SM)
                            .child(
                                div()
                                    .text_style(TextStyle::Title2)
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme.ink())
                                    .child("What should the flow do?"),
                            )
                            .child(div().text_color(theme.ink_muted()).child(
                                "Describe a journey. The Planner turns it into steps, the \
                                 Operator walks them on the simulator while you watch, and \
                                 Crampet writes the flow from the walk you approve.",
                            )),
                    )
                    .child(composer),
            )
            .child(div().flex_grow(2.).flex_basis(gpui::relative(0.)))
            .into_any_element()
    }

    fn make_start_composer(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<FeedComposer>, [Subscription; 2]) {
        let this = cx.weak_entity();
        let composer = cx.new(|cx| {
            let accessory = this.clone();
            let action = this.clone();
            FeedComposer::new(
                "Sign in with the test account and open Settings",
                window,
                cx,
            )
            .accessory(move |_, cx| start_accessory(&accessory, cx))
            .action(move |_, cx| {
                let can_start = action
                    .upgrade()
                    .is_some_and(|this| this.read(cx).model.authoring.can_start());
                author_button("author", !can_start, &action, cx, |this, cx| {
                    this.start_authoring(cx);
                })
                .help(format!(
                    "Plan the journey, then walk it on the device ({})",
                    command_return().label()
                ))
                .into_any_element()
            })
        });
        let input = composer.read(cx).input().clone();
        let typed = cx.subscribe(&input, |this, input: Entity<TextInput>, event, cx| {
            if *event == TextInputEvent::Changed {
                input
                    .read(cx)
                    .text()
                    .clone_into(&mut this.model.authoring.intent);
                cx.notify();
            }
        });
        let submitted = cx.subscribe(&composer, |this, _, _: &FeedComposerEvent, cx| {
            if this.model.authoring.can_start() {
                this.start_authoring(cx);
            }
        });
        (composer, [typed, submitted])
    }
}

/// The start form's environment picker, then the device the toolbar picked.
fn start_accessory(this: &WeakEntity<ProjectWindow>, cx: &mut App) -> AnyElement {
    let Some(window) = this.upgrade() else {
        return div().into_any_element();
    };
    let theme = cx.theme();
    let window = window.read(cx);
    let authoring = &window.model.authoring;
    let picked = authoring
        .environment
        .as_ref()
        .map_or_else(|| "No environment".to_owned(), |name| format!("Env {name}"));
    let open = window.menu == Some(Menu::AuthorEnvironment);
    let mut items = vec![MenuItem::new(
        "No environment",
        authoring.environment.is_none(),
        on_window(this, |this, cx| {
            this.model.authoring.environment = None;
            this.menu = None;
            cx.notify();
        }),
    )];
    for name in authoring.environments() {
        let picked = name.clone();
        items.push(MenuItem::new(
            format!("Env {name}"),
            authoring.environment.as_ref() == Some(name),
            on_window(this, move |this, cx| {
                this.model.authoring.environment = Some(picked.clone());
                this.menu = None;
                cx.notify();
            }),
        ));
    }
    let device = format!("On {}", window.model.run_setup.device_title());
    div()
        .flex()
        .items_center()
        .gap(Space::MD)
        .child(
            div()
                .flex_none()
                .child(
                    div()
                        .id("author-environment")
                        .flex()
                        .items_center()
                        .gap(Space::XS)
                        .cursor_pointer()
                        .text_color(theme.ink_muted())
                        .on_click(on_window(this, |this, cx| {
                            this.menu = if this.menu == Some(Menu::AuthorEnvironment) {
                                None
                            } else {
                                Some(Menu::AuthorEnvironment)
                            };
                            cx.notify();
                        }))
                        .child(picked)
                        .child(
                            Icon::ChevronDown
                                .image()
                                .size(gpui::px(10.))
                                .color(theme.ink_subtle()),
                        ),
                )
                .when(open, |picker| {
                    picker.child(crampet_design_system::menu_popup(items, theme))
                }),
        )
        .child(device)
        .into_any_element()
}

/// Author, with its key hint: the start form's and an ended session's.
fn author_button(
    id: &'static str,
    disabled: bool,
    this: &WeakEntity<ProjectWindow>,
    cx: &App,
    action: impl Fn(&mut ProjectWindow, &mut Context<ProjectWindow>) + 'static,
) -> Button {
    let theme = cx.theme();
    Button::new(id, "Author")
        .kind(ButtonKind::Agent)
        .icon(Icon::Sparkles)
        .trailing(KeyHint::shortcut(command_return()).on(hint_ink(ButtonKind::Agent, theme)))
        .disabled(disabled)
        .on_click(on_window(this, action))
}

/// The card's main action, on ⌘↩ as the start form's.
fn primary(
    id: &'static str,
    title: &'static str,
    icon: Icon,
    disabled: bool,
    this: &WeakEntity<ProjectWindow>,
    cx: &App,
    action: impl Fn(&mut ProjectWindow, &mut Context<ProjectWindow>) + 'static,
) -> Button {
    let theme = cx.theme();
    Button::new(id, title)
        .kind(ButtonKind::Primary)
        .icon(icon)
        .trailing(KeyHint::shortcut(command_return()).on(hint_ink(ButtonKind::Primary, theme)))
        .disabled(disabled)
        .on_click(on_window(this, action))
}

/// What the composer's slots read: the session's state and the person's words, now.
#[allow(
    clippy::struct_excessive_bools,
    reason = "what Swift's composer read off its state"
)]
struct Now {
    is_busy: bool,
    is_empty: bool,
    unanswered: usize,
    can_approve: bool,
    confirms: bool,
    environment: Option<String>,
    walk: Option<String>,
    exploring: bool,
}

fn now(this: &WeakEntity<ProjectWindow>, cx: &App) -> Option<Now> {
    let window = this.upgrade()?;
    let window = window.read(cx);
    let authoring = &window.model.authoring;
    let state = authoring.state();
    let edit = &window.author.plan_edit;
    Some(Now {
        is_busy: authoring.is_replying(),
        is_empty: window.author.reply.trim().is_empty(),
        unanswered: state.plan.as_ref().map_or(0, |plan| edit.unanswered(plan)),
        can_approve: state
            .plan
            .as_ref()
            .is_some_and(|plan| edit.can_approve(plan)),
        confirms: state
            .question
            .as_ref()
            .is_some_and(|q| !q.confirms.is_empty()),
        environment: state.environment.clone(),
        walk: presentation::walk_progress(state),
        exploring: state.phase == Some(AuthoringState::Exploring),
    })
}

fn text(text: impl Into<gpui::SharedString>) -> AnyElement {
    div().child(text.into()).into_any_element()
}

fn empty() -> AnyElement {
    div().into_any_element()
}

/// The composer's hint and actions for `mode`, each reading the session as it is when drawn.
#[allow(
    clippy::too_many_lines,
    reason = "one arm per composer, as Swift's switch"
)]
fn with_slots(
    composer: FeedComposer,
    mode: &Mode,
    this: &WeakEntity<ProjectWindow>,
) -> FeedComposer {
    let a = this.clone();
    let b = this.clone();
    let c = this.clone();
    match mode {
        Mode::PlanReview => composer
            .accessory(move |_, cx| match now(&a, cx) {
                Some(now) if now.unanswered > 0 => text(format!(
                    "Answer {} to approve",
                    counted(now.unanswered, "question")
                )),
                _ => empty(),
            })
            .action(move |_, cx| {
                let now = now(&b, cx);
                Button::new("send-back-plan", "Send Back")
                    .kind(ButtonKind::Secondary)
                    .help("Ask the Planner for another plan, with what to change")
                    .disabled(now.as_ref().is_none_or(|n| n.is_busy || n.is_empty))
                    .on_click(on_window(&b, |this, cx| this.send_words(revise, cx)))
                    .into_any_element()
            })
            .action(move |_, cx| {
                let now = now(&c, cx);
                let disabled = now.as_ref().is_none_or(|n| n.is_busy || !n.can_approve);
                let help = if now.as_ref().is_some_and(|n| n.can_approve) {
                    "Walk this plan on the device"
                } else {
                    "Answer the questions first"
                };
                primary(
                    "approve-plan",
                    "Approve",
                    Icon::Check,
                    disabled,
                    &c,
                    cx,
                    |this, cx| {
                        let plan = this.model.authoring.state().plan.clone();
                        if let Some(plan) = plan {
                            let plan = this.author.plan_edit.applied(&plan);
                            this.approve_plan(plan, cx);
                        }
                    },
                )
                .help(format!("{help} ({})", command_return().label()))
                .into_any_element()
            }),
        Mode::Question => composer
            .accessory(move |_, cx| match now(&a, cx) {
                Some(now) if now.confirms => text("Or allow it above"),
                _ => empty(),
            })
            .action(move |_, cx| {
                let now = now(&b, cx);
                Button::new("send-answer", "Send")
                    .kind(ButtonKind::Primary)
                    .disabled(now.as_ref().is_none_or(|n| n.is_busy || n.is_empty))
                    .on_click(on_window(&b, |this, cx| this.send_words(answer, cx)))
                    .into_any_element()
            }),
        Mode::WalkReview => composer
            .action(move |_, cx| {
                let now = now(&b, cx);
                Button::new("send-back-walk", "Send Back")
                    .kind(ButtonKind::Secondary)
                    .help("Walk it again from a clean launch, with what to change")
                    .disabled(now.as_ref().is_none_or(|n| n.is_busy || n.is_empty))
                    .on_click(on_window(&b, |this, cx| this.send_words(reject, cx)))
                    .into_any_element()
            })
            .action(move |_, cx| {
                let busy = now(&c, cx).is_none_or(|n| n.is_busy);
                primary(
                    "approve-walk",
                    "Approve",
                    Icon::Check,
                    busy,
                    &c,
                    cx,
                    |this, cx| {
                        this.author_reply(AuthoringReply::ApproveRecording, cx);
                    },
                )
                .help(format!(
                    "Write the flow from this walk ({})",
                    command_return().label()
                ))
                .into_any_element()
            }),
        Mode::Save => composer
            .action(move |_, cx| {
                let busy = now(&b, cx).is_none_or(|n| n.is_busy);
                Button::new("discard", "Discard")
                    .kind(ButtonKind::Ghost)
                    .help("End the session without saving")
                    .disabled(busy)
                    .on_click(on_window(
                        &b,
                        super::super::window::ProjectWindow::cancel_authoring,
                    ))
                    .into_any_element()
            })
            .action(move |_, cx| {
                let busy = now(&c, cx).is_none_or(|n| n.is_busy);
                primary("save", "Save", Icon::Download, busy, &c, cx, |this, cx| {
                    this.author_reply(AuthoringReply::Save, cx);
                })
                .help(format!(
                    "Add the flow to the project ({})",
                    command_return().label()
                ))
                .into_any_element()
            }),
        Mode::Ended => composer
            .accessory(move |_, cx| {
                let environment = now(&a, cx).and_then(|n| n.environment);
                text(environment.map_or_else(
                    || "No environment".to_owned(),
                    |name| format!("Environment {name}"),
                ))
            })
            .action(move |_, cx| {
                let empty = now(&b, cx).is_none_or(|n| n.is_empty);
                author_button("author-another", empty, &b, cx, |this, cx| {
                    this.send_words(start_another, cx);
                })
                .into_any_element()
            }),
        Mode::Working(_) => composer
            .accessory(move |_, cx| {
                let now = now(&a, cx);
                match now.and_then(|n| n.walk.filter(|_| n.exploring)) {
                    Some(progress) => text(format!(
                        "{progress} · {} to stop",
                        Shortcut::command('.').label()
                    )),
                    None => text(format!("{} to stop", Shortcut::command('.').label())),
                }
            })
            .action(move |_, _| {
                StopButton::new("stop-authoring")
                    .help(format!(
                        "Stop the session; nothing is saved ({})",
                        Shortcut::command('.').label()
                    ))
                    .on_click(on_window(
                        &b,
                        super::super::window::ProjectWindow::cancel_authoring,
                    ))
                    .into_any_element()
            }),
    }
}
