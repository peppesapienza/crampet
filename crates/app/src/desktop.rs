//! The app's windows: Welcome, one window per checkout
//! (D60), Settings and a recorded session. A GPUI global holds which are open.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use crampet_design_system::Theme;
use crampet_features::OpenSettings;
use crampet_features::runtime::Runtime;
use crampet_features::sessions::recorded::RecordedSessionView;
use crampet_features::settings::{self, SettingsView};
use crampet_features::welcome::{self, WelcomeView};
use crampet_features::window::ProjectWindow;
use crampet_workspace::window::{Appearance, CheckoutReference, OpenCheckouts, ProjectWindowModel};
use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, Entity, Global, PathPromptOptions, TitlebarOptions, Window,
    WindowBounds, WindowOptions, px, size,
};
use tokio::runtime::Handle;

use crate::commands::{
    self, Hide, HideOthers, OpenLogFile, OpenProject, OpenSessionLog, Quit, ShowAll,
};
use crate::quick_look::{FilePreview, SystemPreview};
use crate::shell::{Content, Shell};
use crate::stored::{Stored, WindowState};
use crate::{EngineServices, appearance, decorations};

/// What the windows are made of.
#[derive(Debug)]
pub struct Setup {
    pub services: Arc<EngineServices>,
    /// The runtime Engine runs on, which the views' jobs share.
    pub runtime: Handle,
    pub stored: Stored,
    /// Each window's file preview.
    pub preview: fn() -> Box<dyn FilePreview>,
}

/// The OS's preview.
pub fn system_preview() -> Box<dyn FilePreview> {
    Box::<SystemPreview>::default()
}

/// Which window: there's one of each.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Welcome,
    Settings,
    Project(CheckoutReference),
    Recorded(PathBuf),
}

#[derive(Debug, Clone)]
pub struct OpenWindow {
    pub key: Key,
    pub handle: AnyWindowHandle,
    pub shell: Entity<Shell>,
}

#[derive(Debug)]
struct Desktop {
    services: Arc<EngineServices>,
    stored: Stored,
    preview: fn() -> Box<dyn FilePreview>,
    windows: Vec<OpenWindow>,
    /// Asked for and not there yet, as GPUI opens a window in a task.
    opening: HashSet<Key>,
    checkouts: OpenCheckouts,
}

impl Global for Desktop {}

/// Binds the keys, builds the menus and gets ready to open windows.
pub fn init(setup: Setup, cx: &mut App) {
    Runtime::with_handle(setup.runtime, cx);
    cx.set_global(Desktop {
        services: setup.services,
        stored: setup.stored,
        preview: setup.preview,
        windows: Vec::new(),
        opening: HashSet::new(),
        checkouts: OpenCheckouts::default(),
    });
    crampet_design_system::tokens::load_fonts(cx);
    crampet_design_system::text_input::bind_keys(cx);
    cx.bind_keys(commands::bindings());
    cx.set_menus(commands::menus());
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &OpenSettings, cx| open_settings(cx));
    cx.on_action(|_: &OpenProject, cx| choose_project(cx));
    cx.on_action(|_: &OpenLogFile, cx| {
        cx.open_with_system(&crate::log::file(cx.global::<Desktop>().stored.store()));
    });
    cx.on_action(|_: &OpenSessionLog, cx| choose_session_log(cx));
    cx.on_window_closed(|cx, id| {
        let desktop = cx.global_mut::<Desktop>();
        let Some(index) = desktop
            .windows
            .iter()
            .position(|w| w.handle.window_id() == id)
        else {
            return;
        };
        let closed = desktop.windows.remove(index);
        if let Key::Project(checkout) = &closed.key {
            desktop.stored.closed(checkout);
            desktop.services.release_simulators(checkout);
            // Welcome opens again when the last project window closes.
            if desktop.checkouts.closed(checkout) {
                open_welcome(cx);
            }
        }
        // As on each OS: the Mac's app stays in the Dock without a window, others quit.
        let desktop = cx.global::<Desktop>();
        if !cfg!(target_os = "macos") && desktop.windows.is_empty() && desktop.opening.is_empty() {
            cx.quit();
        }
    })
    .detach();
    apply_appearance(cx);
}

/// At launch: the project windows that were open, or Welcome.
pub fn launch(cx: &mut App) {
    let restored: Vec<CheckoutReference> = cx
        .global::<Desktop>()
        .stored
        .open_checkouts()
        .iter()
        .filter(|c| c.folder.is_dir())
        .cloned()
        .collect();
    if restored.is_empty() {
        open_welcome(cx);
    }
    for checkout in restored {
        open_project(checkout, cx);
    }
}

/// The Dock's icon clicked: Welcome when no window is open.
pub fn reopen(cx: &mut App) {
    if cx.global::<Desktop>().windows.is_empty() {
        open_welcome(cx);
    }
}

pub fn windows(cx: &App) -> Vec<OpenWindow> {
    cx.global::<Desktop>().windows.clone()
}

pub fn find(key: &Key, cx: &App) -> Option<OpenWindow> {
    cx.global::<Desktop>()
        .windows
        .iter()
        .find(|w| &w.key == key)
        .cloned()
}

pub fn open_welcome(cx: &mut App) {
    let services = Arc::clone(&cx.global::<Desktop>().services);
    let options = fixed("Welcome to Crampet", welcome::WIDTH, welcome::HEIGHT, cx);
    open(Key::Welcome, options, cx, move |_, cx| {
        Content::Welcome(cx.new(|cx| WelcomeView::new(services, cx)))
    });
}

pub fn open_settings(cx: &mut App) {
    let desktop = cx.global::<Desktop>();
    let (appearance, services) = (desktop.stored.appearance(), Arc::clone(&desktop.services));
    let options = fixed("Settings", settings::WIDTH, settings::HEIGHT, cx);
    open(Key::Settings, options, cx, move |_, cx| {
        Content::Settings(cx.new(|cx| SettingsView::new(appearance, services, cx)))
    });
}

/// The checkout's window, which comes forward if it's already open. It shows what it showed
/// last time.
pub fn open_project(checkout: CheckoutReference, cx: &mut App) {
    let desktop = cx.global::<Desktop>();
    let services = Arc::clone(&desktop.services);
    let remembered = desktop.stored.window(&checkout);
    let options = resizable(&checkout.name(), 1200., 760., cx);
    open(Key::Project(checkout.clone()), options, cx, move |_, cx| {
        let mut model = ProjectWindowModel::new(checkout, services);
        if let Some(state) = remembered {
            model.set_route(state.route);
            model.is_inspector_presented = state.inspector;
        }
        Content::Project(cx.new(|cx| ProjectWindow::new(model, cx)))
    });
}

/// A session folder, or the `events.ndjson` in one, replayed.
pub fn open_recorded(location: PathBuf, cx: &mut App) {
    let options = resizable("Recorded Session", 760., 640., cx);
    open(
        Key::Recorded(location.clone()),
        options,
        cx,
        move |_, cx| Content::Recorded(cx.new(|cx| RecordedSessionView::new(&location, cx))),
    );
}

/// Opens the project `folder` is in, through Welcome, which says why when it can't.
pub fn open_folder(folder: PathBuf, cx: &mut App) {
    open_welcome(cx);
    cx.spawn(async move |cx| {
        // The window is there a turn or two after it's asked for.
        for _ in 0..100 {
            let welcome = cx.update(|cx| {
                find(&Key::Welcome, cx).and_then(|w| match w.shell.read(cx).content() {
                    Content::Welcome(welcome) => Some(welcome.clone()),
                    _ => None,
                })
            });
            if let Some(welcome) = welcome {
                welcome.update(cx, |welcome, cx| welcome.open(folder, cx));
                return;
            }
            cx.background_executor()
                .timer(std::time::Duration::from_millis(20))
                .await;
        }
    })
    .detach();
}

/// File ▸ Open Project…
fn choose_project(cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some("Open".into()),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = chosen.await
            && let Some(folder) = paths.into_iter().next()
        {
            cx.update(|cx| open_folder(folder, cx));
        }
    })
    .detach();
}

fn choose_session_log(cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: true,
        multiple: false,
        prompt: Some("Open".into()),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = chosen.await
            && let Some(location) = paths.into_iter().next()
        {
            cx.update(|cx| open_recorded(location, cx));
        }
    })
    .detach();
}

/// Keeps what a project window shows, for the next time it opens.
pub(crate) fn remember(checkout: &CheckoutReference, state: WindowState, cx: &mut App) {
    cx.global_mut::<Desktop>()
        .stored
        .set_window(checkout, state);
}

/// Settings' choice, applied to every window and kept (D57).
pub fn set_appearance(choice: Appearance, cx: &mut App) {
    cx.global_mut::<Desktop>().stored.set_appearance(choice);
    apply_appearance(cx);
}

/// Draws every window in the chosen appearance, or the OS's under System.
pub fn apply_appearance(cx: &mut App) {
    let choice = cx.global::<Desktop>().stored.appearance();
    appearance::set_native(choice, cx);
    let appearance = match choice {
        Appearance::System => cx.window_appearance().into(),
        Appearance::Light => crampet_design_system::Appearance::Light,
        Appearance::Dark => crampet_design_system::Appearance::Dark,
    };
    Theme::set(appearance, cx);
    cx.refresh_windows();
}

/// Brings `key`'s window forward, or makes it.
fn open(
    key: Key,
    options: WindowOptions,
    cx: &mut App,
    content: impl FnOnce(&mut Window, &mut App) -> Content + 'static,
) {
    if let Some(open) = find(&key, cx) {
        // Deferred, as the window may be the one that asked.
        cx.defer(move |cx| {
            let _ = open
                .handle
                .update(cx, |_, window, _| window.activate_window());
        });
        return;
    }
    if !cx.global_mut::<Desktop>().opening.insert(key.clone()) {
        return;
    }
    let preview = cx.global::<Desktop>().preview;
    let registered = key.clone();
    let window = cx.open_window(options, move |window, cx| {
        // A window sized to its content makes room for a title bar of ours.
        let has_own_bar = matches!(registered, Key::Project(_));
        if decorations::draws_bar(window, has_own_bar) {
            let content = window.viewport_size();
            window.resize(size(
                content.width,
                content.height + decorations::BAR_HEIGHT,
            ));
        }
        let content = content(window, cx);
        let shell = cx.new(|cx| Shell::new(content, preview(), window, cx));
        shell.update(cx, |shell, cx| shell.focus_content(window, cx));
        opened(
            OpenWindow {
                key: registered,
                handle: window.window_handle(),
                shell: shell.clone(),
            },
            cx,
        );
        shell
    });
    cx.spawn(async move |cx| {
        if let Err(error) = window.await {
            tracing::error!("couldn't open a window: {error:#}");
            cx.update(|cx| cx.global_mut::<Desktop>().opening.remove(&key));
        }
    })
    .detach();
}

fn opened(window: OpenWindow, cx: &mut App) {
    let desktop = cx.global_mut::<Desktop>();
    desktop.opening.remove(&window.key);
    let key = window.key.clone();
    desktop.windows.push(window);
    let Key::Project(checkout) = key else {
        return;
    };
    desktop.checkouts.opened(checkout.clone());
    desktop.stored.opened(&checkout);
    // A project's window takes Welcome's place.
    if let Some(welcome) = find(&Key::Welcome, cx) {
        cx.defer(move |cx| {
            let _ = welcome
                .handle
                .update(cx, |_, window, _| window.remove_window());
        });
    }
}

/// A window with the OS's own controls, centred. Its title bar is the OS's too (D77), except on
/// macOS, where ours runs under the traffic lights (D83).
fn resizable(title: &str, width: f32, height: f32, cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title.to_owned().into()),
            appears_transparent: cfg!(target_os = "macos"),
            traffic_light_position: Some(decorations::TRAFFIC_LIGHTS),
        }),
        // Where Linux's desktops group the app's windows.
        app_id: Some("dev.crampet.app".to_owned()),
        ..WindowOptions::default()
    }
}

/// One whose content has one size.
fn fixed(title: &str, width: f32, height: f32, cx: &App) -> WindowOptions {
    WindowOptions {
        is_resizable: false,
        ..resizable(title, width, height, cx)
    }
}
