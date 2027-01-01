//! The app's wiring without a screen: its windows on GPUI's test platform, over a real Engine
//! with fake devices, driven by their keys.

use crate::engine_support;
use crate::support;

use std::cell::RefCell;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use crampet_app::desktop::{self, Key, OpenWindow, Setup};
use crampet_app::quick_look::FilePreview;
use crampet_app::shell::Content;
use crampet_app::stored::{Stored, WindowState};
use crampet_design_system::{ActiveTheme, Appearance as ThemeAppearance};
use crampet_features::window::ProjectWindow;
use crampet_primitives::CrampetError;
use crampet_workspace::window::{Appearance, CheckoutReference, Route};
use engine_support::runs::Setup as Engine;
use gpui::{App, Entity, TestAppContext};
use support::Harness;

thread_local! {
    /// What the windows' previews were asked to show; GPUI's tests run on one thread.
    static PREVIEWED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

#[derive(Debug, Default)]
struct Recorder(bool);

impl FilePreview for Recorder {
    fn show(&mut self, file: &Path, _: &App) -> Result<(), CrampetError> {
        PREVIEWED.with_borrow_mut(|shown| shown.push(file.to_path_buf()));
        self.0 = true;
        Ok(())
    }

    fn close(&mut self) {
        self.0 = false;
    }

    fn is_open(&self) -> bool {
        self.0
    }
}

struct Running {
    harness: Harness,
    store: PathBuf,
}

impl Running {
    /// The app, started over `prepare`'s stored state, with its windows opened.
    fn start(
        cx: &mut TestAppContext,
        prepare: impl FnOnce(&mut Stored, &CheckoutReference),
    ) -> Self {
        // Engine answers from tokio's threads.
        cx.executor().allow_parking();
        let harness = Harness::new(Engine::default());
        let store = engine_support::folder();
        let mut stored = Stored::load(&store);
        prepare(&mut stored, &CheckoutReference::of(&harness.project));
        let setup = Setup {
            services: harness.services.clone(),
            runtime: harness.runtime.handle().clone(),
            stored,
            preview: || Box::new(Recorder::default()),
        };
        cx.update(|cx| {
            desktop::init(setup, cx);
            desktop::launch(cx);
        });
        cx.run_until_parked();
        Self { harness, store }
    }

    fn checkout(&self) -> CheckoutReference {
        CheckoutReference::of(&self.harness.project)
    }

    fn stored(&self) -> Stored {
        Stored::load(&self.store)
    }

    /// The project's window, opened and read.
    fn open_project(&self, cx: &mut TestAppContext) -> (OpenWindow, Entity<ProjectWindow>) {
        let checkout = self.checkout();
        cx.update(|cx| desktop::open_project(checkout.clone(), cx));
        self.project(cx)
    }

    fn project(&self, cx: &mut TestAppContext) -> (OpenWindow, Entity<ProjectWindow>) {
        let key = Key::Project(self.checkout());
        eventually(cx, "the project's window opens", |cx| {
            desktop::find(&key, cx).is_some()
        });
        let window = cx.update(|cx| desktop::find(&key, cx)).unwrap();
        let project = cx.update(|cx| match window.shell.read(cx).content() {
            Content::Project(project) => project.clone(),
            other => panic!("not a project window: {other:?}"),
        });
        eventually(cx, "the project reads", |cx| {
            project.read(cx).model.project().is_some()
        });
        (window, project)
    }
}

/// The toolbar's device picker: the fake project's `crampet.yaml` names no simulator.
fn pick_the_simulator(cx: &mut TestAppContext, project: &Entity<ProjectWindow>) {
    cx.update(|cx| {
        project.update(cx, |project, _| {
            project.model.run_setup.device = Some(engine_support::sim_1());
        });
    });
}

/// Waits for what Engine does on its own threads.
#[track_caller]
fn eventually(cx: &mut TestAppContext, what: &str, holds: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        cx.run_until_parked();
        if cx.update(|cx| holds(cx)) {
            return;
        }
        assert!(Instant::now() < deadline, "never: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Presses keys, `secondary-` being ⌘ on macOS and Ctrl elsewhere.
fn keys(cx: &mut TestAppContext, window: &OpenWindow, keystrokes: &str) {
    let secondary = if cfg!(target_os = "macos") {
        "cmd-"
    } else {
        "ctrl-"
    };
    cx.simulate_keystrokes(window.handle, &keystrokes.replace("secondary-", secondary));
    cx.run_until_parked();
}

fn route(cx: &mut TestAppContext, project: &Entity<ProjectWindow>) -> Route {
    cx.update(|cx| project.read(cx).model.route())
}

fn open_keys(cx: &mut TestAppContext) -> Vec<Key> {
    cx.update(|cx| desktop::windows(cx).into_iter().map(|w| w.key).collect())
}

#[gpui::test]
fn a_first_launch_opens_welcome_which_gives_way_to_a_project_and_returns(cx: &mut TestAppContext) {
    // Given a first launch
    let app = Running::start(cx, |_, _| {});
    assert_eq!(open_keys(cx), [Key::Welcome]);
    let folder = app.harness.project.root.clone();

    // When a project is opened
    cx.update(|cx| desktop::open_folder(folder, cx));
    let (window, _) = app.project(cx);

    // Then its window replaces Welcome and is remembered
    eventually(cx, "Welcome gives way", |cx| {
        desktop::find(&Key::Welcome, cx).is_none()
    });
    assert_eq!(app.stored().open_checkouts(), [app.checkout()]);

    // When the window is closed
    keys(cx, &window, "secondary-w");

    // Then Welcome returns and it's forgotten
    eventually(cx, "Welcome comes back", |cx| {
        desktop::find(&Key::Welcome, cx).is_some()
    });
    assert_eq!(open_keys(cx), [Key::Welcome]);
    assert_eq!(app.stored().open_checkouts(), []);
}

#[gpui::test]
fn a_checkout_has_one_window(cx: &mut TestAppContext) {
    // Given a running app
    let app = Running::start(cx, |_, _| {});

    // When the project is opened twice
    app.open_project(cx);
    app.open_project(cx);

    // Then there's one window
    assert_eq!(open_keys(cx), [Key::Project(app.checkout())]);
}

#[gpui::test]
fn a_launch_restores_the_open_windows_and_what_they_showed(cx: &mut TestAppContext) {
    // Given a stored window on Runs with no inspector
    let app = Running::start(cx, |stored, checkout| {
        stored.opened(checkout);
        stored.set_window(
            checkout,
            WindowState {
                route: Route::Runs,
                inspector: false,
            },
        );
    });

    // When the app launches
    let (_, project) = app.project(cx);

    // Then it comes back as it was
    assert_eq!(open_keys(cx), [Key::Project(app.checkout())]);
    assert_eq!(route(cx, &project), Route::Runs);
    cx.update(|cx| assert!(!project.read(cx).model.is_inspector_presented));
}

#[gpui::test]
fn the_shortcuts_change_the_window_and_it_is_remembered(cx: &mut TestAppContext) {
    // Given a project window
    let app = Running::start(cx, |_, _| {});
    let (window, project) = app.open_project(cx);

    // When New Flow and Toggle Inspector are pressed
    keys(cx, &window, "secondary-n");

    // Then the window changed and is stored
    assert_eq!(route(cx, &project), Route::Author);
    keys(cx, &window, "secondary-alt-i");
    cx.update(|cx| assert!(!project.read(cx).model.is_inspector_presented));

    assert_eq!(
        app.stored().window(&app.checkout()),
        Some(WindowState {
            route: Route::Author,
            inspector: false,
        })
    );
}

#[gpui::test]
fn command_return_authors_from_anywhere_on_the_author_screen(cx: &mut TestAppContext) {
    // Given the Author screen with an intent
    let app = Running::start(cx, |_, _| {});
    let (window, project) = app.open_project(cx);
    keys(cx, &window, "secondary-n");
    cx.update(|cx| {
        project.update(cx, |project, cx| {
            project.model.authoring.intent = "Log in".to_owned();
            cx.notify();
        });
    });
    cx.run_until_parked();

    // When ⌘↩ is pressed
    keys(cx, &window, "secondary-enter");

    // Then Engine is asked to author
    // The fake project may not be able to author; either way Engine was asked.
    eventually(cx, "Author is asked", |cx| {
        let authoring = &project.read(cx).model.authoring;
        authoring.session().is_some() || authoring.failure.is_some()
    });
}

#[gpui::test]
fn the_palette_finds_a_command_and_runs_it(cx: &mut TestAppContext) {
    // Given the palette open
    let app = Running::start(cx, |_, _| {});
    let (window, project) = app.open_project(cx);
    let palette =
        |cx: &mut TestAppContext| cx.update(|cx| window.shell.read(cx).palette().cloned());

    keys(cx, &window, "secondary-k");
    let open = palette(cx).expect("the palette");

    // Then it lists the commands
    let listed = cx.update(|cx| open.read(cx).matches(cx));
    for title in ["Run", "New Flow", "Toggle Inspector", "Settings…"] {
        assert!(listed.contains(&title), "{title} isn't in {listed:?}");
    }

    // When a command is typed and chosen
    cx.simulate_input(window.handle, "toggle insp");
    assert_eq!(
        cx.update(|cx| open.read(cx).matches(cx)),
        ["Toggle Inspector"]
    );
    keys(cx, &window, "enter");

    // Then it runs, and the window has the keyboard again
    assert!(palette(cx).is_none());
    cx.update(|cx| assert!(!project.read(cx).model.is_inspector_presented));
    // The window has the keyboard again.
    keys(cx, &window, "secondary-n");
    assert_eq!(route(cx, &project), Route::Author);
}

#[gpui::test]
fn the_arrows_move_through_the_palette_and_escape_leaves_it(cx: &mut TestAppContext) {
    // Given the palette filtered to two commands
    let app = Running::start(cx, |_, _| {});
    let (window, project) = app.open_project(cx);
    keys(cx, &window, "secondary-k");
    cx.simulate_input(window.handle, "toggle");

    // When the second is picked with the arrows
    // Toggle Sidebar, then Toggle Inspector.
    keys(cx, &window, "down enter");

    // Then it runs
    cx.update(|cx| assert!(!project.read(cx).model.is_inspector_presented));

    // When the palette is reopened and escaped
    keys(cx, &window, "secondary-k");
    keys(cx, &window, "escape");

    // Then it's gone
    cx.update(|cx| assert!(window.shell.read(cx).palette().is_none()));
}

#[gpui::test]
fn settings_choose_the_appearance_and_keep_it(cx: &mut TestAppContext) {
    // Given a dark app with Settings open
    let app = Running::start(cx, |_, _| {});

    cx.update(|cx| assert_eq!(cx.theme().appearance, ThemeAppearance::Dark));
    let (window, _) = app.open_project(cx);

    keys(cx, &window, "secondary-,");
    eventually(cx, "Settings opens", |cx| {
        desktop::find(&Key::Settings, cx).is_some()
    });
    let settings = cx.update(|cx| {
        let window = desktop::find(&Key::Settings, cx).unwrap();
        match window.shell.read(cx).content() {
            Content::Settings(settings) => settings.clone(),
            other => panic!("not Settings: {other:?}"),
        }
    });

    // When Light is chosen
    cx.update(|cx| settings.update(cx, |_, cx| cx.emit(Appearance::Light)));
    cx.run_until_parked();

    // Then it applies and is stored
    cx.update(|cx| assert_eq!(cx.theme().appearance, ThemeAppearance::Light));
    assert_eq!(app.stored().appearance(), Appearance::Light);
}

/// A failed run's heals use the driver too: these tests watch what runs alone do to it.
fn turn_healing_off(app: &Running) {
    OpenOptions::new()
        .append(true)
        .open(app.harness.project.root.join(".crampet/crampet.yaml"))
        .and_then(|mut config| config.write_all(b"healing: { mode: off }\n"))
        .unwrap();
}

/// What happened to the driver between runs.
fn kept_and_stopped(app: &Running) -> Vec<String> {
    let mut log = app.harness.platform.log();
    log.retain(|call| ["restDriver", "reuseDriver", "stopDriver"].contains(&call.as_str()));
    log
}

#[gpui::test]
fn command_r_runs_the_flows_and_keeps_the_driver_until_the_window_closes(cx: &mut TestAppContext) {
    // Given a project window with a simulator
    let app = Running::start(cx, |_, _| {});
    turn_healing_off(&app);
    let (window, project) = app.open_project(cx);
    pick_the_simulator(cx, &project);

    // When Run is pressed
    keys(cx, &window, "secondary-r");

    // Then the run shows and its driver stays
    eventually(cx, "the driver is kept", |_| {
        kept_and_stopped(&app) == ["restDriver"]
    });
    assert!(matches!(route(cx, &project), Route::Session(_)));

    // When the window closes
    keys(cx, &window, "secondary-w");

    // Then the driver stops
    eventually(cx, "closing the window stops it", |_| {
        kept_and_stopped(&app) == ["restDriver", "stopDriver"]
    });
}

#[gpui::test]
fn settings_choose_whether_the_driver_stays(cx: &mut TestAppContext) {
    // Given "Keep the simulator ready" turned off in Settings
    let app = Running::start(cx, |_, _| {});
    turn_healing_off(&app);
    let (window, project) = app.open_project(cx);
    pick_the_simulator(cx, &project);
    cx.update(desktop::open_settings);
    eventually(cx, "Settings opens", |cx| {
        desktop::find(&Key::Settings, cx).is_some()
    });
    cx.update(|cx| {
        let settings = desktop::find(&Key::Settings, cx).unwrap();
        let Content::Settings(settings) = settings.shell.read(cx).content().clone() else {
            panic!("not Settings")
        };
        settings.update(cx, |settings, cx| settings.keep_simulator_ready(false, cx));
    });
    eventually(cx, "the choice is saved", |_| {
        !app.harness.engine.keeps_simulator_ready().unwrap()
    });

    // When the flows run
    keys(cx, &window, "secondary-r");

    // Then the driver stops with the run
    eventually(cx, "the run stops its driver", |_| {
        kept_and_stopped(&app) == ["stopDriver"]
    });
}

#[gpui::test]
fn quick_look_follows_the_evidence_model(cx: &mut TestAppContext) {
    // Given a run's page
    let app = Running::start(cx, |_, _| {});
    let (window, project) = app.open_project(cx);
    pick_the_simulator(cx, &project);
    keys(cx, &window, "secondary-r");
    eventually(cx, "the run's page shows", |cx| {
        project.read(cx).model.evidence().is_some()
    });
    let file = app.store.join("shot.png");

    // When the evidence asks for a file
    cx.update(|cx| {
        project.update(cx, |project, cx| {
            project.model.evidence_mut().unwrap().quick_look = Some(file.clone());
            cx.notify();
        });
    });
    cx.run_until_parked();

    // Then the window's preview shows it
    assert_eq!(PREVIEWED.with_borrow(Clone::clone), [file]);
}
