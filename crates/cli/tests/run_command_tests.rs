mod support;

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
fn no_options_is_a_plain_run() {
    assert_eq!(
        parse(&[]).unwrap().request(),
        RunRequest {
            keeps_driver: KeepsDriver::InBackground,
            ..RunRequest::default()
        }
    );
}

#[test]
fn each_option_maps_to_the_request() {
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
        let request = parse(arguments).unwrap().request();

        assert_eq!(request.recording, recording, "{arguments:?}");
    }
}

#[test]
fn watch_keeps_the_driver_and_is_for_people() {
    for (arguments, keeps) in [
        (&[][..], KeepsDriver::InBackground),
        (&["--watch"], KeepsDriver::InProcess),
        (&["--ci"], KeepsDriver::No),
    ] {
        assert_eq!(parse(arguments).unwrap().request().keeps_driver, keeps);
    }

    for other in [&["--ci"][..], &["--junit", "out.xml"]] {
        let error = parse(&[&["--watch"], other].concat()).unwrap_err();
        let expected = format!("--watch can't be used with {}", other[0]);
        assert_eq!(error.message(), expected);
    }
}

#[test]
fn repeated_options_add_up_and_a_later_var_wins() {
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
        assert_eq!(parse(arguments).unwrap().request().heal, heal);
    }
}

#[test]
fn watch_heals_only_when_asked() {
    let heal = |arguments: &[&str]| parse(arguments).unwrap().request().heal;

    assert_eq!(heal(&["--watch"]), Some(HealMode::Off));
    assert_eq!(
        heal(&["--watch", "--heal", "propose"]),
        Some(HealMode::Propose)
    );
}

#[test]
fn rejects_malformed_arguments() {
    for arguments in [
        &["--var", "NAME"][..],
        &["--var", "1NAME=x"],
        &["--var", "=x"],
        &["--locale", "German"],
        &["--heal", "sometimes"],
        &["--flow"],
        &["positional"],
    ] {
        assert!(parse(arguments).is_err(), "{arguments:?}");
    }
}

#[test]
fn junit_takes_a_path_against_the_current_directory() {
    assert_eq!(parse(&[]).unwrap().junit_file(), None);
    assert_eq!(
        parse(&["--junit", "reports/crampet.xml"])
            .unwrap()
            .junit_file(),
        Some(current_directory().join("reports/crampet.xml"))
    );
    let absolute = std::env::temp_dir().join("crampet.xml");
    assert_eq!(
        parse(&["--junit", absolute.to_str().unwrap()])
            .unwrap()
            .junit_file(),
        Some(absolute)
    );
    assert!(parse(&["--junit"]).is_err());
}

#[test]
fn a_malformed_var_says_why() {
    let message = parse(&["--var", "1A=x"]).unwrap_err().message();
    assert!(message.contains("`1A` isn't a variable name"), "{message}");
}

#[tokio::test]
async fn exit_codes() {
    let args = |words: &[&str]| -> Vec<String> { words.iter().map(|w| (*w).to_owned()).collect() };
    let missing = std::env::temp_dir().join("crampet-no-such-project");
    assert_eq!(
        crampet_cli::main(&args(&["build", "--project", missing.to_str().unwrap()])).await,
        2
    );
    assert_eq!(
        crampet_cli::main(&args(&["run", "--locale", "German"])).await,
        crampet_cli::USAGE_ERROR
    );
    // Help runs as a command and succeeds.
    assert_eq!(crampet_cli::main(&args(&["run", "--help"])).await, 0);
}
