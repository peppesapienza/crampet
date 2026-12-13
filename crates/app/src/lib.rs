//! `crampet-app`: the desktop app's composition root (docs/13-rust-rebuild.md §6). It builds the
//! `Engine`, owns the tokio runtime Engine runs on, implements every port of `crampet-workspace`
//! over the two, and puts `crampet-features`' screens in windows with their menus, keys and
//! command palette. No business logic (boundary 1): each port method is one Engine call, moved
//! to the runtime.

mod appearance;
pub mod bridge;
pub mod commands;
mod decorations;
pub mod desktop;
pub mod log;
pub mod palette;
pub mod quick_look;
mod services;
pub mod shell;
pub mod smoke;
pub mod stored;

use std::cell::Cell;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use crampet_engine::{Engine, EngineConfiguration};

use tokio::runtime::{Handle, Runtime};

use crate::bridge::Bridge;
pub use crate::services::EngineServices;

/// How long quitting waits for the sessions to end. A cancelled run gives its driver a shutdown
/// request and a few seconds' grace before stopping it.
const QUIT_PATIENCE: Duration = Duration::from_secs(15);

/// The engine, the runtime it runs on and the services over both, for as long as the app runs.
#[derive(Debug)]
pub struct App {
    pub services: Arc<EngineServices>,
    engine: Engine,
    runtime: Runtime,
}

impl App {
    /// Starts the runtime on threads of its own and builds the `Engine` on it. Fails when the
    /// threads can't be started.
    pub fn start(configuration: EngineConfiguration) -> io::Result<Self> {
        // Two workers, as spike 11 measured: they carry events and wait on child processes,
        // and calls that block go to tokio's blocking pool.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("crampet-engine")
            .enable_all()
            .build()?;
        let engine = {
            let _entered = runtime.enter();
            Engine::new(configuration)
        };
        Ok(Self::new(engine, runtime))
    }

    /// The app over `engine`, whose sessions run on `runtime`.
    pub fn new(engine: Engine, runtime: Runtime) -> Self {
        let services = Arc::new(EngineServices::new(
            engine.clone(),
            Bridge::new(runtime.handle().clone()),
        ));
        Self {
            services,
            engine,
            runtime,
        }
    }

    /// The runtime Engine runs on, which the views' jobs share
    /// (`crampet_features::runtime::Runtime::with_handle`).
    pub fn runtime(&self) -> &Handle {
        self.runtime.handle()
    }

    /// Quits from GPUI's quit hook, which every way of quitting reaches. Not after `run` returns:
    /// on macOS the process ends inside it.
    pub fn quit_with(self, cx: &mut gpui::App) {
        let app = Cell::new(Some(self));
        // The work is done before the future: GPUI gives that 200 ms.
        cx.on_app_quit(move |_| {
            if let Some(app) = app.take() {
                app.quit();
            }
            std::future::ready(())
        })
        .detach();
    }

    /// Cancels the running sessions, waiting at most `QUIT_PATIENCE` for them to end, then stops
    /// the runtime, which kills every process still running (D75).
    pub fn quit(self) {
        let ended = self
            .runtime
            .block_on(async { tokio::time::timeout(QUIT_PATIENCE, self.engine.shutdown()).await });
        if ended.is_err() {
            tracing::warn!("a session didn't stop in time; its processes are killed");
        }
        self.runtime.shutdown_timeout(Duration::from_secs(1));
    }
}
