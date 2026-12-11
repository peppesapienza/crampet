//! `Welcome/`: the Welcome window, the Projects screen (docs/09-macos-app.md, Screens). Open a
//! recent project or another folder, set a folder up as a project, and see whether this machine
//! is ready. Opening a project's window is the app's: the view emits [`Opened`].

use std::path::PathBuf;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, EventEmitter, FontWeight, PathPromptOptions, SharedString, Task,
    Window, div, px,
};

use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, ControlSize, PlatformText, Radius, SelectableText, Space,
    StatusBadge, StatusDot, StatusTone, TextStyle, Theme, TypeStyled, panel_surface,
};
use crampet_engine::doctor::{Check, Item, Requirement, Status, Verdict};
use crampet_primitives::CrampetError;
use crampet_projects::{AppTarget, KnownProject, ProjectDescriptor};
use crampet_workspace::step::Step;
use crampet_workspace::welcome::{
    DoctorModel, Doctoring, InitPhase, InitProjectModel, ProjectInitializing, RecentProjectListing,
    RecentProjectsModel, known_project_name,
};
use crampet_workspace::window::{CheckoutReference, OpenProjectModel, ProjectOpening};

use crate::presentation::abbreviating_with_tilde;
use crate::runtime::{self, drive};
use crampet_design_system::{ContentUnavailable, Spinner, radio, sheet};

pub const WIDTH: f32 = 800.;
pub const HEIGHT: f32 = 520.;
const ICON_SIZE: f32 = 56.;
const DOCTOR_WIDTH: f32 = 400.;
const INIT_WIDTH: f32 = 520.;

/// What Welcome asks of Engine.
pub trait WelcomeServices:
    ProjectOpening + ProjectInitializing + RecentProjectListing + Doctoring + 'static
{
}

impl<T: ProjectOpening + ProjectInitializing + RecentProjectListing + Doctoring + 'static>
    WelcomeServices for T
{
}

/// A project to open a window for: one the user opened or just set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened(pub CheckoutReference);

/// `WelcomeView.swift`.
pub struct WelcomeView {
    pub opening: OpenProjectModel,
    pub recents: RecentProjectsModel,
    pub doctor: DoctorModel,
    pub initializing: Option<InitProjectModel>,
    initializer: Arc<dyn ProjectInitializing>,
    /// A checkout to open, emitted at the next render: a step's answer has no `Context`.
    opened: Option<CheckoutReference>,
    preloading: bool,
    recents_task: Task<()>,
    doctor_task: Task<()>,
    opening_task: Task<()>,
    init_task: Task<()>,
}

impl std::fmt::Debug for WelcomeView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WelcomeView")
            .field("recents", &self.recents)
            .field("doctor", &self.doctor)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<Opened> for WelcomeView {}

impl WelcomeView {
    /// Reads the recent projects and runs the doctor unless it has a report, as the window's two
    /// `.task`s do when it appears.
    pub fn new(projects: Arc<impl WelcomeServices>, cx: &mut Context<Self>) -> Self {
        Self::make(projects, false, cx)
    }

    /// The window once its reads have answered, for the gallery.
    pub fn preloaded(projects: Arc<impl WelcomeServices>, cx: &mut Context<Self>) -> Self {
        Self::make(projects, true, cx)
    }

    fn make(projects: Arc<impl WelcomeServices>, preloading: bool, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            opening: OpenProjectModel::new(projects.clone()),
            recents: RecentProjectsModel::new(projects.clone()),
            doctor: DoctorModel::new(projects.clone()),
            initializing: None,
            initializer: projects,
            opened: None,
            preloading,
            recents_task: Task::ready(()),
            doctor_task: Task::ready(()),
            opening_task: Task::ready(()),
            init_task: Task::ready(()),
        };
        let recents = view
            .recents
            .begin_load()
            .lens(|view: &mut Self| Some(&mut view.recents));
        view.recents_task = view.run(recents, cx);
        view.check_doctor_if_needed(cx);
        view.preloading = false;
        view
    }

    /// `.task { await doctor.checkIfNeeded() }`, each time the window appears.
    pub fn check_doctor_if_needed(&mut self, cx: &mut Context<Self>) {
        let step = self.doctor.begin_check_if_needed().lens(Self::doctor_lens);
        self.doctor_task = self.run(step, cx);
    }

    #[allow(clippy::unnecessary_wraps, reason = "a lens's signature")]
    fn doctor_lens(view: &mut Self) -> Option<&mut DoctorModel> {
        Some(&mut view.doctor)
    }

    fn init_lens(view: &mut Self) -> Option<&mut InitProjectModel> {
        view.initializing.as_mut()
    }

    fn run(&mut self, step: Step<Self>, cx: &mut Context<Self>) -> Task<()> {
        if self.preloading {
            runtime::block_on(step, self, cx);
            Task::ready(())
        } else {
            drive(step, cx)
        }
    }

    /// The init wizard for `folder`, inspecting it.
    pub fn set_up(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.initializing = Some(InitProjectModel::new(folder, self.initializer.clone()));
        self.inspect(cx);
    }

    fn inspect(&mut self, cx: &mut Context<Self>) {
        let Some(model) = self.initializing.as_mut() else {
            return;
        };
        let step = model.begin_inspect().lens(Self::init_lens);
        self.init_task = self.run(step, cx);
        cx.notify();
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        let Some(create) = self
            .initializing
            .as_mut()
            .and_then(InitProjectModel::begin_create)
        else {
            return;
        };
        let step = Step::then(create, |view: &mut Self, created| {
            let checkout = view
                .initializing
                .as_mut()
                .and_then(|m| m.finish_create(created));
            if let Some(checkout) = checkout {
                view.initializing = None;
                view.opened = Some(checkout);
            }
        });
        self.init_task = self.run(step, cx);
        cx.notify();
    }

    /// Opens the project `folder` is in. The window stays meanwhile, its buttons disabled, so
    /// there's nothing to cancel.
    #[allow(clippy::needless_pass_by_value, reason = "a chosen folder's handler")]
    pub fn open(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let read = self.opening.begin_checkout(&folder);
        let step = Step::then(read, |view: &mut Self, opened| {
            view.opened = view.opening.finish_checkout(opened);
        });
        self.opening_task = self.run(step, cx);
        cx.notify();
    }

    /// A folder from the system's panel, then `then` with it.
    fn choose_folder(
        prompt: &'static str,
        then: fn(&mut Self, PathBuf, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn(async move |view, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            view.update(cx, |view, cx| then(view, folder, cx)).ok();
        })
        .detach();
    }

    fn header(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let is_opening = self.opening.is_opening();
        div()
            .flex()
            .items_center()
            .gap(Space::LG)
            .child(app_icon(theme))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::XXS)
                    .child(
                        div()
                            .text_size(px(26.))
                            .line_height(px(32.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.ink())
                            .child("Crampet"),
                    )
                    .child(
                        div()
                            .text_style(TextStyle::Body)
                            .text_color(theme.ink_muted())
                            .child("Deterministic, self-healing e2e tests for iOS apps."),
                    ),
            )
            .child(div().flex_1())
            .child(
                Button::new("set-up-project", "Set Up Project…")
                    .kind(ButtonKind::Secondary)
                    .size(ControlSize::Large)
                    .icon(Icon::SquarePlus)
                    .disabled(is_opening)
                    .on_click(cx.listener(|_, _, _, cx| {
                        Self::choose_folder("Set Up", Self::set_up, cx);
                    })),
            )
            .child(
                Button::new("open-project", "Open Project…")
                    .kind(ButtonKind::Primary)
                    .size(ControlSize::Large)
                    .icon(Icon::Folder)
                    .disabled(is_opening)
                    .on_click(cx.listener(|_, _, _, cx| {
                        Self::choose_folder("Open", Self::open, cx);
                    })),
            )
    }

    fn recents_panel(&mut self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let is_opening = self.opening.is_opening();
        let panel = div()
            .flex()
            .flex_col()
            .flex_1()
            // A long path is cut short, rather than pushing the health panel off the window.
            .min_w_0()
            .h_full()
            .gap(Space::MD)
            .child(headline("Recent Projects", theme));
        if self.recents.projects.is_empty() {
            return panel.child(
                ContentUnavailable::new("No Recent Projects", Icon::Clock)
                    .description("Projects you open or set up show here."),
            );
        }
        let rows = self
            .recents
            .projects
            .iter()
            .enumerate()
            .map(|(index, project)| {
                let root = project.root.clone();
                recent_row(index, project, theme)
                    .when(!is_opening, |row| {
                        row.cursor_pointer()
                            .hover(|row| row.bg(theme.raised()))
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.open(root.clone(), cx)),
                            )
                    })
                    .into_any_element()
            });
        panel.child(
            div()
                .id("recent-projects")
                .flex()
                .flex_col()
                .flex_1()
                .overflow_y_scroll()
                .children(rows),
        )
    }

    fn doctor_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let doctor = &self.doctor;
        let mut header = div()
            .flex()
            .items_center()
            .gap(Space::SM)
            .child(headline(PlatformText::CURRENT.this_computer, theme))
            .children(
                doctor
                    .report()
                    .map(|report| verdict(report.verdict(), report.has_warnings())),
            )
            .child(div().flex_1());
        if doctor.is_checking() {
            header = header.child(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.ink_muted())
                    .child(format!(
                        "{} of {}",
                        doctor.finished().len(),
                        Item::ALL.len()
                    )),
            );
        }
        header = header.child(
            Button::new("check-again", "Check Again")
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small)
                .icon(Icon::RotateCw)
                .disabled(doctor.is_checking())
                .on_click(cx.listener(|view, _, _, cx| {
                    let step = view.doctor.begin_recheck().lens(Self::doctor_lens);
                    view.doctor_task = view.run(step, cx);
                    cx.notify();
                })),
        );
        let rows = Item::ALL
            .iter()
            .map(|item| match doctor.finished().get(item) {
                Some(check) => doctor_row(check, theme).into_any_element(),
                None => pending_row(*item, theme).into_any_element(),
            });
        // The panel is as tall as the window leaves it, and its checks scroll in what's left.
        panel_surface(div(), &theme)
            .flex()
            .flex_col()
            .flex_none()
            .w(px(DOCTOR_WIDTH))
            .h_full()
            .p(Space::LG)
            .gap(Space::MD)
            .child(header)
            .child(
                div()
                    .id("doctor-checks")
                    .debug_selector(|| "doctor-checks".into())
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
            .into_any_element()
    }

    fn init_sheet(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = self.initializing.as_ref()?;
        let theme = cx.theme();
        let (name, folder, can_create) = (
            model.name(),
            model.folder.display().to_string(),
            model.can_create(),
        );
        let body = self.init_content(cx);
        let content = div()
            .flex()
            .flex_col()
            .gap(Space::LG)
            .w(px(INIT_WIDTH))
            .p(Space::XL)
            .bg(theme.canvas())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::XXS)
                    .child(
                        div()
                            .text_style(TextStyle::Title2)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.ink())
                            .child(format!("Set Up {name}")),
                    )
                    .child(
                        div()
                            .text_style(TextStyle::Caption)
                            .text_color(theme.ink_subtle())
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(folder),
                    ),
            )
            .child(body)
            .child(
                div()
                    .flex()
                    .gap(Space::SM)
                    .child(div().flex_1())
                    .child(
                        Button::new("init-cancel", "Cancel")
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Large)
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.initializing = None;
                                view.init_task = Task::ready(());
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("init-create", "Set Up Project")
                            .kind(ButtonKind::Primary)
                            .size(ControlSize::Large)
                            .disabled(!can_create)
                            .on_click(cx.listener(|view, _, _, cx| view.create(cx))),
                    ),
            );
        Some(sheet("init-project", content, theme))
    }

    /// Esc: out of the alert, or out of setting a folder up.
    pub fn cancel_action(&mut self, cx: &mut Context<Self>) {
        if self.opening.failure.take().is_none() {
            self.initializing = None;
            self.init_task = Task::ready(());
        }
        cx.notify();
    }

    /// Return: the alert's OK, or Set Up Project once the folder can be.
    pub fn default_action(&mut self, cx: &mut Context<Self>) {
        if self.opening.failure.take().is_some() {
            cx.notify();
        } else if self
            .initializing
            .as_ref()
            .is_some_and(InitProjectModel::can_create)
        {
            self.create(cx);
        }
    }

    fn init_content(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let Some(model) = self.initializing.as_ref() else {
            return div().into_any_element();
        };
        if let Some(descriptor) = model.descriptor() {
            let mut detection = div()
                .flex()
                .flex_col()
                .gap(Space::LG)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .child(div().text_color(theme.ink_muted()).child("Found"))
                        .child(StatusBadge::new(
                            descriptor.kind.title(),
                            if model.unsupported().is_none() {
                                StatusTone::Pass
                            } else {
                                StatusTone::Fail
                            },
                        )),
                )
                .child(evidence(descriptor, theme));
            detection = match model.unsupported() {
                Some(unsupported) => {
                    detection.child(failure_label("unsupported", unsupported, theme))
                }
                None => detection.child(self.targets(descriptor.clone(), cx)),
            };
            if let Some(failure) = self
                .initializing
                .as_ref()
                .and_then(InitProjectModel::failure)
            {
                detection = detection.child(failure_label("init-failure", failure, theme));
            }
            detection.into_any_element()
        } else if let Some(failure) = model.failure() {
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(Space::MD)
                .child(failure_label("inspect-failure", failure, theme))
                .child(
                    Button::new("init-try-again", "Try Again")
                        .kind(ButtonKind::Secondary)
                        .size(ControlSize::Large)
                        .on_click(cx.listener(|view, _, _, cx| view.inspect(cx))),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .gap(Space::MD)
                .child(Spinner::new().small())
                .child(div().text_color(theme.ink_muted()).child(
                    "Looking at the project. Xcode lists its schemes, which takes a few seconds.",
                ))
                .into_any_element()
        }
    }

    fn targets(&mut self, descriptor: ProjectDescriptor, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let Some(model) = self.initializing.as_ref() else {
            return div();
        };
        let is_creating = model.phase() == InitPhase::Creating;
        let title = if descriptor.targets.len() == 1 {
            "The app to test"
        } else {
            "Choose the app to test"
        };
        let options = descriptor
            .targets
            .into_iter()
            .enumerate()
            .map(|(index, target)| {
                let selected = model.selected_target.as_ref() == Some(&target);
                let label = target_title(&target);
                div()
                    .id(("init-target", index))
                    .flex()
                    .items_center()
                    .gap(Space::SM)
                    .when(is_creating, |option| {
                        option.opacity(crampet_design_system::button::DISABLED_OPACITY)
                    })
                    .when(!is_creating, |option| {
                        option
                            .cursor_pointer()
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if let Some(model) = view.initializing.as_mut() {
                                    model.selected_target = Some(target.clone());
                                }
                                cx.notify();
                            }))
                    })
                    .child(radio(selected, theme))
                    // A long scheme or bundle id wraps inside the sheet.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(theme.ink())
                            .child(label),
                    )
            });
        div()
            .flex()
            .flex_col()
            .gap(Space::SM)
            .child(headline(title, theme))
            .children(options)
            .child(
                div()
                    .text_style(TextStyle::Caption)
                    .text_color(theme.ink_muted())
                    .child(
                        "Writes .crampet/ with a new project id, the app and the newest iPhone \
                         simulator pinned. Commit it: the id names the project on every clone and \
                         CI runner.",
                    ),
            )
    }

    fn failure_alert(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let failure = self.opening.failure.as_ref()?;
        let theme = cx.theme();
        let message = match &failure.hint {
            Some(hint) => format!("{}\n\n{hint}", failure.message),
            None => failure.message.clone(),
        };
        let content = div()
            .flex()
            .flex_col()
            .gap(Space::MD)
            .w(px(260.))
            .p(Space::LG)
            .bg(theme.raised())
            .child(
                div()
                    .text_style(TextStyle::Headline)
                    .text_color(theme.ink())
                    .child("Can't Open This Folder"),
            )
            .child(
                div()
                    .text_style(TextStyle::Callout)
                    .text_color(theme.ink_muted())
                    .child(message),
            )
            .child(
                Button::new("open-failure-ok", "OK")
                    .kind(ButtonKind::Primary)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.opening.failure = None;
                        cx.notify();
                    })),
            );
        Some(sheet("open-failure", content, theme))
    }
}

impl Render for WelcomeView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(checkout) = self.opened.take() {
            cx.emit(Opened(checkout));
        }
        let theme = cx.theme();
        let header = self.header(cx);
        let recents = self.recents_panel(cx);
        let doctor = self.doctor_panel(cx);
        let init = self.init_sheet(cx);
        let alert = self.failure_alert(cx);
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(Space::XL)
            .p(Space::XL)
            .bg(theme.canvas())
            .text_style(TextStyle::Body)
            .text_color(theme.ink())
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .gap(Space::LG)
                    .child(recents)
                    .child(doctor),
            )
            .children(init)
            .children(alert)
    }
}

/// The app's icon: a stand-in tile until the app bundle's icon is a resource GPUI can draw.
fn app_icon(theme: Theme) -> Div {
    div()
        .size(px(ICON_SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(12.))
        .bg(theme.glacier())
        .text_size(px(30.))
        .font_weight(FontWeight::BOLD)
        .text_color(theme.canvas())
        .child("C")
}

fn headline(title: impl Into<SharedString>, theme: Theme) -> Div {
    div()
        .text_style(TextStyle::Headline)
        .text_color(theme.ink())
        .child(title.into())
}

fn recent_row(index: usize, project: &KnownProject, theme: Theme) -> gpui::Stateful<Div> {
    div()
        .id(("recent-project", index))
        .flex()
        .items_center()
        .gap(Space::MD)
        .px(Space::MD)
        .py(Space::SM)
        .w_full()
        .rounded(Radius::CONTROL)
        .child(Icon::Package.image().size(px(16.)).color(theme.ink_muted()))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(Space::XXS)
                .child(
                    div()
                        .text_color(theme.ink())
                        .child(known_project_name(project)),
                )
                .child(
                    div()
                        .text_style(TextStyle::Caption)
                        .text_color(theme.ink_subtle())
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(abbreviating_with_tilde(&project.root)),
                ),
        )
}

fn verdict(verdict: Verdict, has_warnings: bool) -> StatusBadge {
    match verdict {
        Verdict::NotReady => StatusBadge::new("Can't run flows", StatusTone::Fail),
        Verdict::ReadyForRuns => StatusBadge::new("Agents need fixes", StatusTone::Attention),
        Verdict::Ready if has_warnings => StatusBadge::new("Needs a look", StatusTone::Attention),
        Verdict::Ready => StatusBadge::new("Ready", StatusTone::Pass),
    }
}

pub fn status_tone(status: Status) -> StatusTone {
    match status {
        Status::Passed => StatusTone::Pass,
        Status::Warned => StatusTone::Attention,
        Status::Failed => StatusTone::Fail,
        Status::Skipped => StatusTone::Neutral,
    }
}

/// A check that hasn't answered yet, with what it looks at.
fn pending_row(item: Item, theme: Theme) -> Div {
    div()
        .flex()
        .items_start()
        .gap(Space::MD)
        .py(Space::SM)
        .child(div().w(Space::LG).child(Spinner::new().small()))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(Space::XS)
                .child(div().text_color(theme.ink()).child(item.title()))
                .child(
                    div()
                        .text_style(TextStyle::Callout)
                        .text_color(theme.ink_muted())
                        .child(item.purpose()),
                ),
        )
}

fn doctor_row(check: &Check, theme: Theme) -> Div {
    let summary_color = if check.status == Status::Failed {
        theme.fail()
    } else {
        theme.ink_muted()
    };
    let id = |part: &str| SharedString::from(format!("doctor-{}-{part}", check.item.title()));
    div()
        .flex()
        .items_start()
        .gap(Space::MD)
        .py(Space::SM)
        .child(div().pt(Space::XS).child(StatusDot::new(
            SharedString::from(format!("doctor-{}", check.item.title())),
            status_tone(check.status),
        )))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(Space::XS)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::SM)
                        .child(div().text_color(theme.ink()).child(check.item.title()))
                        .when(check.item.requirement() == Requirement::Agents, |line| {
                            line.child(
                                div()
                                    .text_style(TextStyle::Caption)
                                    .text_color(theme.ink_subtle())
                                    .child("agents only"),
                            )
                        }),
                )
                .child(
                    div()
                        .text_style(TextStyle::Callout)
                        .text_color(summary_color)
                        .child(SelectableText::new(id("summary"), check.summary.clone())),
                )
                .children(check.hint.clone().map(|hint| {
                    div()
                        .debug_selector(|| "doctor-hint".into())
                        .text_style(TextStyle::Callout)
                        .text_color(theme.ink())
                        .child(SelectableText::new(id("hint"), hint))
                })),
        )
}

fn evidence(descriptor: &ProjectDescriptor, theme: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(Space::XS)
        .p(Space::MD)
        .rounded(Radius::CONTROL)
        .bg(theme.surface())
        .children(descriptor.evidence.iter().enumerate().map(|(index, line)| {
            div()
                .code_style(TextStyle::Caption)
                .text_color(theme.ink_muted())
                .child(SelectableText::new(("init-evidence", index), line.clone()))
        }))
}

fn failure_label(name: &str, error: &CrampetError, theme: Theme) -> Div {
    let id = |part: &str| SharedString::from(format!("{name}-{part}"));
    div()
        .flex()
        .flex_col()
        .gap(Space::XS)
        .child(
            div()
                .flex()
                .gap(Space::SM)
                .text_color(theme.fail())
                .child(
                    Icon::TriangleAlert
                        .image()
                        .size(px(14.))
                        .color(theme.fail()),
                )
                .child(SelectableText::new(id("message"), error.message.clone())),
        )
        .children(error.hint.clone().map(|hint| {
            div()
                .text_style(TextStyle::Callout)
                .text_color(theme.ink_muted())
                .child(SelectableText::new(id("hint"), hint))
        }))
}

/// `Scheme · bundle id · container`, as the wizard lists a target.
pub fn target_title(target: &AppTarget) -> String {
    match target {
        AppTarget::Ios(ios) => format!(
            "{} · {} · {}",
            ios.scheme,
            ios.bundle_id,
            ios.container.path()
        ),
    }
}

#[cfg(test)]
mod tests {
    use crampet_workspace::welcome::DoctorChecks;
    use gpui::{TestAppContext, size};

    use super::*;

    /// A host that can't run flows, as a Linux or Windows one reports it.
    #[derive(Debug)]
    struct Unready;

    impl Doctoring for Unready {
        fn doctor(&self) -> DoctorChecks {
            let (sender, checks) = DoctorChecks::channel();
            for item in Item::ALL {
                let mut check = Check::new(item, Status::Failed, "iOS apps need a Mac");
                check.hint = Some(
                    "Crampet builds and runs iOS apps with Xcode and its simulators, which only \
                     a Mac has: use one to run flows."
                        .to_owned(),
                );
                let _ = sender.send(check);
            }
            checks
        }
    }

    #[gpui::test]
    fn the_checks_wrap_and_scroll_inside_the_window(cx: &mut TestAppContext) {
        cx.update(crate::runtime::Runtime::init);
        let services = Arc::new(crate::gallery::WelcomePreview::new());
        let (_, cx) = cx.add_window_view(|_, cx| {
            let mut view = WelcomeView::preloaded(services, cx);
            view.doctor = DoctorModel::new(Arc::new(Unready));
            view.preloading = true;
            view.check_doctor_if_needed(cx);
            view
        });
        cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
        cx.run_until_parked();

        let checks = cx.debug_bounds("doctor-checks").expect("drawn");
        assert!(checks.bottom() <= px(HEIGHT) - Space::XL, "{checks:?}");
        assert!(checks.right() <= px(WIDTH) - Space::XL, "{checks:?}");
        let hint = cx.debug_bounds("doctor-hint").expect("drawn");
        assert!(hint.right() <= checks.right(), "{hint:?} in {checks:?}");
        // Two lines or more.
        assert!(
            hint.size.height > TextStyle::Callout.line_height(),
            "{hint:?}"
        );
    }
}
