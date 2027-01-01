//! The `crampet` command (docs/08-interfaces.md §4): parses the command line as the Swift build
//! did, with the same help, usage errors and exit codes, and calls `Engine` for everything else
//! (boundary 1).
//!
//! Exit codes: 0 success; 1 a flow failed; 3 healing applied repairs to commit; 2 an environment, config or other error (`error:` and
//! `hint:` on stderr); 64 a usage error; 130 Ctrl-C.

pub mod authoring_report;
pub mod commands;
pub mod device_input;
pub mod heal_report;
pub mod help;
pub mod interrupt;
pub mod logging;
pub mod output;
pub mod parse;
pub mod report;
pub mod spec;

use commands::Command;
use interrupt::Interrupt;
use parse::Invocation;

/// The exit code of a command line swift-argument-parser refuses (`EX_USAGE`).
pub const USAGE_ERROR: u8 = 64;

/// Parses `args` (without the program's name) and runs the command; returns the exit code.
/// Needs a Tokio runtime.
pub async fn main(args: &[String]) -> u8 {
    let (path, parsed) = match parse::parse(args) {
        Ok(Invocation::Help(path)) => {
            println!("{}", help::help(&path));
            return 0;
        }
        Ok(Invocation::Version) => {
            println!("{}", spec::VERSION);
            return 0;
        }
        Ok(Invocation::Command(path, parsed)) => (path, parsed),
        Err(refused) => {
            eprint!("{}", refused.report());
            return USAGE_ERROR;
        }
    };
    let command = match Command::new(&path, &parsed) {
        Ok(command) => command,
        Err(error) => {
            eprint!("{}", error.report(&path));
            return USAGE_ERROR;
        }
    };
    let interrupt = Interrupt::listen().unwrap_or_else(|_| Interrupt::never());
    let result = if command.handles_interrupts() {
        command.execute(interrupt).await
    } else {
        let mut pressed = interrupt.clone();
        tokio::select! {
            result = command.execute(interrupt) => result,
            // Dropping the command stops what it started.
            () = pressed.pressed() => return 130,
        }
    };
    match result {
        Ok(code) => code,
        Err(error) => {
            output::report_error(&error);
            tracing::error!("{error:#}");
            2
        }
    }
}
