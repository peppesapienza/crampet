//! `CRAMPET_LOG`: off by default, so the output is the baseline's; at a level, errors show where
//! they were made.

use std::path::PathBuf;
use std::process::{Command, Output};

use crampet_cli::logging::level;
use tracing::level_filters::LevelFilter;

/// `env list` in a folder that isn't a project: an error from the engine, with no device.
fn env_list(log: Option<&str>) -> Output {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("not-a-project");
    std::fs::create_dir_all(&folder).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_crampet"));
    command.args(["env", "list", "--project"]).arg(&folder);
    command.env_remove("CRAMPET_LOG");
    if let Some(log) = log {
        command.env("CRAMPET_LOG", log);
    }
    command.output().unwrap()
}

#[test]
fn levels_are_named_in_any_case() {
    // When / Then each name reads as its level, anything else as none
    assert_eq!(level("debug"), Some(LevelFilter::DEBUG));
    assert_eq!(level("WARN"), Some(LevelFilter::WARN));
    assert_eq!(level("off"), Some(LevelFilter::OFF));
    assert_eq!(level("loud"), None);
}

#[test]
fn without_a_level_stderr_holds_only_the_error() {
    // When a command fails with `CRAMPET_LOG` unset
    let stderr = String::from_utf8(env_list(None).stderr).unwrap();

    // Then no source location is printed
    assert!(
        stderr.starts_with("error: No Crampet project at "),
        "{stderr}"
    );
    assert!(!stderr.contains("[at "), "{stderr}");
}

#[test]
fn at_a_level_an_error_says_where_it_was_made() {
    // When a command fails with `CRAMPET_LOG=error`
    let output = env_list(Some("error"));

    // Then it exits 2 and names the source location
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.starts_with("error: No Crampet project at "),
        "{stderr}"
    );
    assert!(stderr.contains("[at crates"), "{stderr}");
}

#[test]
fn a_value_that_is_not_a_level_is_warned_about() {
    // When `CRAMPET_LOG` holds a word that isn't a level
    let stderr = String::from_utf8(env_list(Some("loud")).stderr).unwrap();

    // Then a warning comes first
    assert!(
        stderr.starts_with("warning: CRAMPET_LOG=loud isn't a level"),
        "{stderr}"
    );
}
