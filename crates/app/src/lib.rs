//! `crampet-app`: the desktop app's composition root (docs/13-rust-rebuild.md §6). It builds the
//! `Engine`, owns the tokio runtime Engine runs on, and implements every port of
//! `crampet-workspace` over the two. No business logic (boundary 1): each port method is one
//! Engine call, moved to the runtime. The window, menus and command palette aren't here yet.

pub mod bridge;
pub mod quick_look;
mod services;

use std::io;
use std::sync::Arc;
use std::time::Duration;

use crampet_engine::{Engine, EngineConfiguration};
use tokio::runtime::{Handle, Runtime};

use crate::bridge::Bridge;
pub use crate::services::EngineServices;

/// The runtime and the services on it, for as long as the app runs.
#[derive(Debug)]
pub struct App {
    pub services: Arc<EngineServices>,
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
        let services = Arc::new(EngineServices::new(
            engine,
            Bridge::new(runtime.handle().clone()),
        ));
        Ok(Self { services, runtime })
    }

    /// The runtime Engine runs on, which the views' jobs share
    /// (`crampet_features::runtime::Runtime::with_handle`).
    pub fn runtime(&self) -> &Handle {
        self.runtime.handle()
    }

    /// Stops the runtime, giving what runs on it a second to finish.
    pub fn quit(self) {
        self.runtime.shutdown_timeout(Duration::from_secs(1));
    }
}
