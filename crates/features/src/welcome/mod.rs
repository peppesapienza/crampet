//! `Welcome/`: the Welcome window, the Projects screen (docs/09-macos-app.md, Screens). Open a
//! recent project or another folder, set a folder up as a project, and see whether this machine
//! is ready. Opening a project's window is the app's: the view emits [`Opened`].

mod alert;
mod doctor;
mod init;
mod recents;

use std::path::PathBuf;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    Context, Div, EventEmitter, FontWeight, PathPromptOptions, SharedString, Task, Window, div, px,
};

use crampet_design_system::Icon;
use crampet_design_system::{
    ActiveTheme, Button, ButtonKind, ControlSize, Space, TextStyle, Theme, TypeStyled,
};
use crampet_workspace::step::Step;
use crampet_workspace::welcome::{
    DoctorModel, Doctoring, InitProjectModel, ProjectInitializing, RecentProjectListing,
    RecentProjectsModel,
};
use crampet_workspace::window::{CheckoutReference, OpenProjectModel, ProjectOpening};

use crate::runtime::{self, drive};

pub use doctor::status_tone;
pub use init::target_title;

pub const WIDTH: f32 = 800.;
pub const HEIGHT: f32 = 520.;
const ICON_SIZE: f32 = 56.;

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

/// The Welcome window: open a project, or one opened before.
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
    /// Reads the recent projects and runs the doctor unless it has a report.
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

    /// Runs the doctor unless it has a report; called each time the window appears.
    pub fn check_doctor_if_needed(&mut self, cx: &mut Context<Self>) {
        let step = self.doctor.begin_check_if_needed().lens(Self::doctor_lens);
        self.doctor_task = self.run(step, cx);
    }

    #[expect(clippy::unnecessary_wraps, reason = "a lens's signature")]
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

    /// Opens the project `folder` is in. The window stays meanwhile, its buttons disabled, so
    /// there's nothing to cancel.
    #[expect(clippy::needless_pass_by_value, reason = "a chosen folder's handler")]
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

#[cfg(test)]
mod tests {
    use crampet_engine::doctor::{Check, Item, Status};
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
        // Given failed checks with long hints
        cx.update(crate::runtime::Runtime::init);
        let services = Arc::new(crate::gallery::WelcomePreview::new());
        let (_, cx) = cx.add_window_view(|_, cx| {
            let mut view = WelcomeView::preloaded(services, cx);
            view.doctor = DoctorModel::new(Arc::new(Unready));
            view.preloading = true;
            view.check_doctor_if_needed(cx);
            view
        });

        // When they're drawn in Welcome's window
        cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
        cx.run_until_parked();

        // Then they stay inside it, the hint wrapping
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
