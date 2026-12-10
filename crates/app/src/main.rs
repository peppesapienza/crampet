//! `Crampet`, the desktop app. It starts the runtime and builds the `Engine`; the window comes
//! with the screens (#311).

use std::process::ExitCode;

use crampet_app::App;
use crampet_engine::EngineConfiguration;

fn main() -> ExitCode {
    let configuration = match EngineConfiguration::from_process() {
        Ok(configuration) => configuration,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    match App::start(configuration) {
        Ok(app) => {
            app.quit();
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
