use crate::support;

use std::collections::BTreeMap;
use std::path::PathBuf;

use crampet_cli::commands::RunCommand;
use crampet_cli::help::UsageError;
use crampet_device::{DeviceId, DeviceLocale};
use crampet_engine::{KeepsDriver, Recording, RunRequest};
use crampet_execution::{HealMode, Trigger};
use crampet_primitives::FlowId;

fn parse(args: &[&str]) -> Result<RunCommand, UsageError> {
    let (spec, parsed) = support::parsed("crampet run", args)?;
    RunCommand::new(spec, &parsed)
}

fn current_directory() -> PathBuf {
    std::env::current_dir().unwrap()
}

#[test]
fn run_without_options_is_a_plain_run_that_keeps_the_driver() {
    // When / Then only the driver is kept
    assert_eq!(
        parse(&[]).unwrap().request(),
        RunRequest {
            keeps_driver: KeepsDriver::InBackground,
            ..RunRequest::default()
        }
    );
}

#[test]
fn every_run_option_maps_to_the_request() {
    // When every option is given
    let command = parse(&[
        "--flow",
        "auth.sign-in",
        "pay.delete-card",
        "--tag",
        "smoke",
        "--env",
        "local",
        "--var",
        "TEST_USER_EMAIL=qa@example.com",
        "QUERY=a=b",
        "--locale",
        "de-DE",
        "--device-id",
        "434520FE-6536-47E8-BAEF-84D1A8A00F6D",
        "--heal",
        "off",
        "--ci",
        "--artifacts-dir",
        "out",
    ])
    .unwrap();

    // Then each reaches the request
    let request = command.request();
    assert_eq!(
        request.flows,
        vec![FlowId::new("auth.sign-in"), FlowId::new("pay.delete-card")]
    );
    assert_eq!(request.tags, vec!["smoke".to_owned()]);
    assert_eq!(request.environment.as_deref(), Some("local"));
    assert_eq!(
        request.variables,
        BTreeMap::from([
            ("TEST_USER_EMAIL".to_owned(), "qa@example.com".to_owned()),
            ("QUERY".to_owned(), "a=b".to_owned()),
        ])
    );
    assert_eq!(request.locale, DeviceLocale::new("de_DE"));
    assert_eq!(
        request.device,
        Some(DeviceId::new("434520FE-6536-47E8-BAEF-84D1A8A00F6D"))
    );
    assert_eq!(request.heal, Some(HealMode::Off));
    assert_eq!(request.trigger, Trigger::Ci);
    assert_eq!(
        request.artifacts_directory,
        Some(current_directory().join("out"))
    );
}

#[test]
fn only_a_ci_run_records_by_steps() {
    for (arguments, recording) in [
        (&[][..], Recording::Continuous),
        (&["--watch"], Recording::Continuous),
        (&["--ci"], Recording::Steps),
        (&["--no-recording"], Recording::Off),
        (&["--ci", "--no-recording"], Recording::Off),
    ] {
        // When these options are read
        let request = parse(arguments).unwrap().request();

        // Then the run records as they say
        assert_eq!(request.recording, recording, "{arguments:?}");
    }
}

#[test]
fn watch_keeps_the_driver_in_process_and_refuses_ci_options() {
    // Given plain, watching and CI runs
    for (arguments, keeps) in [
        (&[][..], KeepsDriver::InBackground),
        (&["--watch"], KeepsDriver::InProcess),
        (&["--ci"], KeepsDriver::No),
    ] {
        // When / Then each keeps the driver its own way
        assert_eq!(parse(arguments).unwrap().request().keeps_driver, keeps);
    }

    // Given the options meant for CI
    for other in [&["--ci"][..], &["--junit", "out.xml"]] {
        // When / Then `--watch` refuses them by name
        let error = parse(&[&["--watch"], other].concat()).unwrap_err();
        let expected = format!("--watch can't be used with {}", other[0]);
        assert_eq!(error.message(), expected);
    }
}

#[test]
fn repeated_options_add_up_and_a_later_var_wins() {
    // When options are repeated
    let request = parse(&[
        "--flow",
        "a",
        "--flow",
        "b",
        "--var",
        "NAME=first",
        "--var",
        "NAME=second",
        "EMPTY=",
    ])
    .unwrap()
    .request();

    // Then flows add up and the later value wins
    assert_eq!(request.flows, vec![FlowId::new("a"), FlowId::new("b")]);
    assert_eq!(
        request.variables,
        BTreeMap::from([
            ("NAME".to_owned(), "second".to_owned()),
            ("EMPTY".to_owned(), String::new()),
        ])
    );
}

#[test]
fn heal_modes_parse_and_without_one_the_project_decides() {
    for (arguments, heal) in [
        (&[][..], None),
        (&["--ci"], None),
        (&["--heal", "off"], Some(HealMode::Off)),
        (&["--heal", "propose"], Some(HealMode::Propose)),
        (&["--heal", "auto"], Some(HealMode::Auto)),
    ] {
        // When / Then the mode is passed on, if there's one
        let request = parse(arguments).unwrap().request();
        assert_eq!(request.heal, heal, "{arguments:?}");
    }
}

#[test]
fn watch_heals_only_when_asked() {
    let heal = |arguments: &[&str]| parse(arguments).unwrap().request().heal;

    // When / Then watching alone turns healing off
    assert_eq!(heal(&["--watch"]), Some(HealMode::Off));

    // When / Then a mode asked for wins
    assert_eq!(
        heal(&["--watch", "--heal", "propose"]),
        Some(HealMode::Propose)
    );
}

#[test]
fn malformed_run_arguments_are_refused() {
    // Given arguments no run takes
    for arguments in [
        &["--var", "NAME"][..],
        &["--var", "1NAME=x"],
        &["--var", "=x"],
        &["--locale", "German"],
        &["--heal", "sometimes"],
        &["--flow"],
        &["--junit"],
        &["positional"],
    ] {
        // When / Then each is refused
        assert!(parse(arguments).is_err(), "{arguments:?}");
    }
}

#[test]
fn a_junit_path_is_resolved_against_the_current_directory() {
    // Given no path, a relative one and an absolute one
    let absolute = std::env::temp_dir().join("crampet.xml");
    for (arguments, expected) in [
        (&[][..], None),
        (
            &["--junit", "reports/crampet.xml"],
            Some(current_directory().join("reports/crampet.xml")),
        ),
        (
            &["--junit", absolute.to_str().unwrap()],
            Some(absolute.clone()),
        ),
    ] {
        // When / Then the report file is that
        assert_eq!(
            parse(arguments).unwrap().junit_file(),
            expected,
            "{arguments:?}"
        );
    }
}

#[test]
fn a_malformed_var_says_why() {
    // When a variable name starts with a digit
    let message = parse(&["--var", "1A=x"]).unwrap_err().message();

    // Then the message names it
    assert!(message.contains("`1A` isn't a variable name"), "{message}");
}

#[tokio::test]
async fn main_exits_zero_for_help_two_for_an_error_and_usage_for_bad_arguments() {
    // Given command lines, with a project folder that isn't there
    let missing = std::env::temp_dir().join("crampet-no-such-project");
    let missing = missing.to_str().unwrap();
    for (arguments, expected) in [
        (&["build", "--project", missing][..], 2),
        (&["run", "--locale", "German"], crampet_cli::USAGE_ERROR),
        (&["run", "--help"], 0),
    ] {
        let words: Vec<String> = arguments.iter().map(|word| (*word).to_owned()).collect();

        // When the command runs
        let code = crampet_cli::main(&words).await;

        // Then it exits with its code
        assert_eq!(code, expected, "{arguments:?}");
    }
}
