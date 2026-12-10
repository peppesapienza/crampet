//! The smoke run (#320): with `CRAMPET_SMOKE=<folder>`, the app shows Welcome, then the project
//! in `CRAMPET_SMOKE_PROJECT`, then the recorded session in `CRAMPET_SMOKE_SESSION` replayed, and
//! quits. It's how CI opens the real app on each OS (`scripts/smoke-app.sh`).
//!
//! Once a window has drawn, the app writes `<folder>/<name>.ready` and waits for
//! `<folder>/<name>.shot`, so the screenshot is taken of a window that's there.

use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crampet_workspace::window::{CheckoutReference, Route};
use gpui::{AnyWindowHandle, App, AsyncApp};

use crate::desktop::{self, Key};
use crate::shell::Content;

const PATIENCE: Duration = Duration::from_mins(1);

/// What the `CRAMPET_SMOKE` variables ask for.
#[derive(Debug)]
pub struct Smoke {
    folder: PathBuf,
    project: PathBuf,
    session: PathBuf,
}

impl Smoke {
    /// `None` for an ordinary launch.
    pub fn from_env() -> Option<Self> {
        Some(Self {
            folder: std::env::var_os("CRAMPET_SMOKE")?.into(),
            project: std::env::var_os("CRAMPET_SMOKE_PROJECT")?.into(),
            session: std::env::var_os("CRAMPET_SMOKE_SESSION")?.into(),
        })
    }

    /// Runs beside the app, which it quits when done. A failure ends the process with status 1:
    /// quitting through GPUI would end it with 0.
    pub fn start(self, cx: &mut App) {
        cx.spawn(async move |cx| match self.run(cx).await {
            Ok(()) => cx.update(|cx| cx.quit()),
            Err(error) => {
                eprintln!("smoke: {error}");
                std::process::exit(1);
            }
        })
        .detach();
    }

    async fn run(&self, cx: &mut AsyncApp) -> Result<(), String> {
        let welcome = until(cx, "Welcome opens", |cx| {
            desktop::find(&Key::Welcome, cx).map(|w| w.handle)
        })
        .await?;
        self.shown("welcome", welcome, cx).await?;

        let checkout = CheckoutReference {
            folder: self.project.clone(),
        };
        let key = Key::Project(checkout.clone());
        cx.update(|cx| desktop::open_project(checkout, cx));
        let (window, project) = until(cx, "the project's window opens", |cx| {
            let window = desktop::find(&key, cx)?;
            match window.shell.read(cx).content() {
                Content::Project(project) => Some((window.handle, project.clone())),
                _ => None,
            }
        })
        .await?;
        until(cx, "the project reads", |cx| {
            project.read(cx).model.project().map(|_| ())
        })
        .await?;
        // The Flows screen, as Overview has nothing of the project's to show yet.
        project.update(cx, |project, cx| {
            project.model.set_route(Route::Flows);
            cx.notify();
        });
        until(cx, "the flows are listed", |cx| {
            let flows = project.read(cx).model.flows.as_ref()?;
            (!flows.rows().is_empty()).then_some(())
        })
        .await?;
        self.shown("project", window, cx).await?;

        let key = Key::Recorded(self.session.clone());
        let session = self.session.clone();
        cx.update(|cx| desktop::open_recorded(session, cx));
        let (window, recorded) = until(cx, "the session's window opens", |cx| {
            let window = desktop::find(&key, cx)?;
            match window.shell.read(cx).content() {
                Content::Recorded(recorded) => Some((window.handle, recorded.clone())),
                _ => None,
            }
        })
        .await?;
        until(cx, "the session replays to its end", |cx| {
            let state = &recorded.read(cx).model.run.state;
            state.phase().is_terminal().then_some(())
        })
        .await?;
        self.shown("session", window, cx).await
    }

    /// Waits for `window` to draw, then for its screenshot to be taken.
    async fn shown(
        &self,
        name: &str,
        window: AnyWindowHandle,
        cx: &mut AsyncApp,
    ) -> Result<(), String> {
        // A few frames, as the first may come before the window is on screen.
        for _ in 0..3 {
            let drawn = Rc::new(Cell::new(false));
            let frame = Rc::clone(&drawn);
            window
                .update(cx, |_, window, _| {
                    window.refresh();
                    window.on_next_frame(move |_, _| frame.set(true));
                })
                .map_err(|e| format!("the {name} window went away: {e:#}"))?;
            until(cx, &format!("the {name} window draws a frame"), |_| {
                drawn.get().then_some(())
            })
            .await?;
        }
        let ready = self.folder.join(format!("{name}.ready"));
        fs::write(&ready, "").map_err(|e| format!("couldn't write {}: {e}", ready.display()))?;
        println!("smoke: the {name} window has drawn");
        let shot = self.folder.join(format!("{name}.shot"));
        until(cx, &format!("the {name} screenshot is taken"), |_| {
            shot.exists().then_some(())
        })
        .await
    }
}

/// Polls `found` until it answers.
async fn until<T>(
    cx: &mut AsyncApp,
    what: &str,
    found: impl Fn(&App) -> Option<T>,
) -> Result<T, String> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(value) = cx.update(|cx| found(cx)) {
            return Ok(value);
        }
        if Instant::now() > deadline {
            return Err(format!("gave up waiting until {what}"));
        }
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
    }
}
