//! A window's root: one of the screens' views, and around it what only the app can do for it —
//! the command palette, the system's open panels, Quick Look and the stored state.

use std::path::PathBuf;

use crampet_features::claude_code::{ChooseClaudeProgram, ChooseConfigDirectory};
use crampet_features::runtime::drive;
use crampet_features::sessions::recorded::RecordedSessionView;
use crampet_features::settings::SettingsView;
use crampet_features::welcome::{Opened, WelcomeView};
use crampet_features::window::{Back, DefaultAction, ProjectWindow};
use crampet_features::{OpenCommandPalette, presentation};
use crampet_workspace::settings::AgentSignInModel;
use crampet_workspace::step::Step;
use gpui::prelude::*;
use gpui::{
    AnyView, App, Context, Entity, FocusHandle, Focusable, PathPromptOptions, Subscription, Window,
    div,
};

use crate::commands::{self, CloseWindow, Minimize, WELCOME, Zoom};
use crate::palette::{CommandPalette, PaletteEvent};
use crate::quick_look::{FilePreview, QuickLook};
use crate::stored::WindowState;
use crate::{decorations, desktop};

/// What a window shows.
#[derive(Debug, Clone)]
pub enum Content {
    Welcome(Entity<WelcomeView>),
    Project(Entity<ProjectWindow>),
    Settings(Entity<SettingsView>),
    /// A session folder replayed (Debug ▸ Open Session Log…).
    Recorded(Entity<RecordedSessionView>),
}

pub struct Shell {
    content: Content,
    /// The window's own focus, for a screen that has none of its own.
    focus: FocusHandle,
    palette: Option<(Entity<CommandPalette>, Subscription)>,
    quick_look: QuickLook<Box<dyn FilePreview>>,
    title: String,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for Shell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell")
            .field("content", &self.content)
            .finish_non_exhaustive()
    }
}

impl Shell {
    pub fn new(
        content: Content,
        preview: Box<dyn FilePreview>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = vec![
            cx.observe_window_appearance(window, |_, _, cx| desktop::apply_appearance(cx)),
            // A focused field that goes away takes the focus with it, and the shortcuts too.
            cx.on_focus_lost(window, Shell::focus_content),
        ];
        match &content {
            Content::Welcome(welcome) => {
                subscriptions.push(cx.subscribe(welcome, |_, _, Opened(checkout), cx| {
                    let checkout = checkout.clone();
                    // Opening its window closes this one, which has to be done with first.
                    cx.defer(move |cx| desktop::open_project(checkout, cx));
                }));
            }
            Content::Project(project) => {
                subscriptions.push(cx.observe(project, |shell, _, cx| {
                    shell.follow_project(cx);
                    cx.notify();
                }));
                // Closing the Quick Look panel makes this window key again, which is how the
                // model learns of it.
                subscriptions.push(cx.observe_window_activation(window, |shell, _, cx| {
                    shell.follow_project(cx);
                }));
            }
            Content::Settings(settings) => {
                subscriptions.push(cx.subscribe(settings, |_, _, appearance, cx| {
                    desktop::set_appearance(*appearance, cx);
                }));
            }
            Content::Recorded(_) => {}
        }
        Self {
            content,
            focus: cx.focus_handle(),
            palette: None,
            quick_look: QuickLook::new(preview),
            title: String::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn content(&self) -> &Content {
        &self.content
    }

    /// The palette, while it's open.
    pub fn palette(&self) -> Option<&Entity<CommandPalette>> {
        self.palette.as_ref().map(|(palette, _)| palette)
    }

    /// Gives the keyboard to the screen, where its shortcuts are handled.
    pub fn focus_content(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = match &self.content {
            Content::Project(project) => project.focus_handle(cx),
            _ => self.focus.clone(),
        };
        window.focus(&handle, cx);
    }

    /// After any change to the project window: Quick Look follows its evidence, and what it
    /// shows is remembered.
    fn follow_project(&mut self, cx: &mut Context<Self>) {
        let Content::Project(project) = &self.content else {
            return;
        };
        let quick_look = &mut self.quick_look;
        let (checkout, state) = project.update(cx, |project, cx| {
            let before = quick_look_file(project);
            if let Err(error) = quick_look.follow(project.model.evidence_mut(), cx) {
                eprintln!("warning: {}", error.message);
            }
            if quick_look_file(project) != before {
                cx.notify();
            }
            (
                project.model.checkout.clone(),
                WindowState {
                    route: project.model.route(),
                    inspector: project.model.is_inspector_presented,
                },
            )
        });
        desktop::remember(&checkout, state, cx);
    }

    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.close_palette(window, cx);
            return;
        }
        let palette = cx.new(|cx| CommandPalette::new(commands::palette_commands(), window, cx));
        let events = cx.subscribe_in(&palette, window, |shell, _, event, window, cx| {
            shell.close_palette(window, cx);
            if let PaletteEvent::Chose(action) = event {
                window.dispatch_action(action.boxed_clone(), cx);
            }
        });
        let handle = palette.focus_handle(cx);
        window.focus(&handle, cx);
        self.palette = Some((palette, events));
        cx.notify();
    }

    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        self.focus_content(window, cx);
        cx.notify();
    }

    /// Claude Code's page: another directory for the login.
    fn choose_config_directory(&mut self, cx: &mut Context<Self>) {
        self.choose_for_agents(false, true, "Use This Directory", cx, |agents, path| {
            agents.begin_set_config_directory(Some(&path))
        });
    }

    /// Claude Code's page: the `claude` to run.
    fn choose_claude_program(&mut self, cx: &mut Context<Self>) {
        self.choose_for_agents(true, false, "Use This Program", cx, |agents, path| {
            agents.begin_set_claude_path(Some(&path))
        });
    }

    fn choose_for_agents(
        &mut self,
        files: bool,
        directories: bool,
        prompt: &'static str,
        cx: &mut Context<Self>,
        then: fn(&mut AgentSignInModel, PathBuf) -> Step<AgentSignInModel>,
    ) {
        let Content::Project(project) = &self.content else {
            return;
        };
        let project = project.downgrade();
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files,
            directories,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = project.update(cx, |project, cx| {
                let step = then(&mut project.model.agents, path)
                    .lens(|project: &mut ProjectWindow| Some(&mut project.model.agents));
                drive(step, cx).detach();
                cx.notify();
            });
        })
        .detach();
    }

    fn title(&self, cx: &App) -> String {
        match &self.content {
            Content::Welcome(_) => "Welcome to Crampet".to_owned(),
            Content::Project(project) => {
                let model = &project.read(cx).model;
                format!(
                    "{} — {}",
                    presentation::route_title(model.route()),
                    model.checkout.name()
                )
            }
            Content::Settings(_) => "Settings".to_owned(),
            Content::Recorded(_) => "Recorded Session".to_owned(),
        }
    }

    fn view(&self) -> AnyView {
        match &self.content {
            Content::Welcome(view) => view.clone().into(),
            Content::Project(view) => view.clone().into(),
            Content::Settings(view) => view.clone().into(),
            Content::Recorded(view) => view.clone().into(),
        }
    }
}

fn quick_look_file(project: &ProjectWindow) -> Option<PathBuf> {
    project.model.evidence().and_then(|e| e.quick_look.clone())
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.title(cx);
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
        let root = div()
            .id("shell")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .on_action(cx.listener(|shell, _: &OpenCommandPalette, window, cx| {
                shell.open_palette(window, cx);
            }))
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .on_action(|_: &Minimize, window, _| window.minimize_window())
            .on_action(|_: &Zoom, window, _| window.zoom_window());
        let root = match &self.content {
            Content::Welcome(welcome) => {
                let (cancel, confirm) = (welcome.clone(), welcome.clone());
                root.key_context(WELCOME)
                    .on_action(move |_: &Back, _, cx| {
                        cancel.update(cx, WelcomeView::cancel_action);
                    })
                    .on_action(move |_: &DefaultAction, _, cx| {
                        confirm.update(cx, WelcomeView::default_action);
                    })
            }
            Content::Project(_) => root
                .on_action(cx.listener(|shell, _: &ChooseConfigDirectory, _, cx| {
                    shell.choose_config_directory(cx);
                }))
                .on_action(cx.listener(|shell, _: &ChooseClaudeProgram, _, cx| {
                    shell.choose_claude_program(cx);
                })),
            Content::Settings(_) | Content::Recorded(_) => root,
        };
        let content = decorations::framed(
            self.view(),
            self.title.clone().into(),
            matches!(self.content, Content::Project(_)),
            window,
            cx,
        );
        root.child(content).children(self.palette().cloned())
    }
}
