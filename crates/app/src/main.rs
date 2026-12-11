//! `Crampet`, the desktop app: the runtime and the `Engine`, then GPUI until the app quits.

// Else Windows opens a console beside the installed app. Debug builds keep it, for their output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use crampet_app::App;
use crampet_app::desktop::{self, Setup};
use crampet_app::log;
use crampet_app::smoke::Smoke;
use crampet_app::stored::Stored;
use crampet_engine::EngineConfiguration;
use gpui::QuitMode;

fn main() -> ExitCode {
    let configuration = match EngineConfiguration::from_process() {
        Ok(configuration) => configuration,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    log::init(configuration.store());
    let stored = Stored::load(configuration.store());
    let app = match App::start(configuration) {
        Ok(app) => app,
        Err(error) => {
            tracing::error!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let setup = Setup {
        services: app.services.clone(),
        runtime: app.runtime().clone(),
        stored,
        preview: desktop::system_preview,
    };
    // The app decides when to quit: it opens Welcome as the last project window closes.
    let application = gpui_platform::application().with_quit_mode(QuitMode::Explicit);
    application.on_reopen(desktop::reopen);
    application.run(move |cx| {
        app.quit_with(cx);
        desktop::init(setup, cx);
        desktop::launch(cx);
        cx.activate(true);
        if let Some(smoke) = Smoke::from_env() {
            smoke.start(cx);
        }
    });
    ExitCode::SUCCESS
}
