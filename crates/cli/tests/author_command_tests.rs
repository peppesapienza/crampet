//! `AuthorCommandTests.swift`: its options. The prompts and the feed it prints follow an
//! authoring session, which lands with the agents (M6).

mod support;

use std::collections::BTreeMap;

use crampet_cli::commands::{AuthorCommand, folder};
use crampet_cli::help::UsageError;
use crampet_device::{DeviceId, DeviceLocale};
use crampet_primitives::FlowId;
use crampet_projects::config::AgentRole;

fn parse(args: &[&str]) -> Result<AuthorCommand, UsageError> {
    let (spec, parsed) = support::parsed("crampet author", args)?;
    AuthorCommand::new(spec, &parsed)
}

#[test]
fn the_intent_alone_is_a_default_request() {
    assert_eq!(
        parse(&["Open the settings"]).unwrap(),
        AuthorCommand {
            intent: "Open the settings".to_owned(),
            env: None,
            locale: None,
            device: None,
            launch_arguments: Vec::new(),
            flow_id: None,
            model: Vec::new(),
            project: folder("."),
        }
    );
}

#[test]
fn each_option_maps_to_the_request() {
    let command = parse(&[
        "Sign in",
        "--env",
        "local",
        "--locale",
        "de-DE",
        "--device-id",
        "434520FE",
        "--launch-arg",
        "-crampetTestMode",
        "--flow-id",
        "auth.sign-in-2",
        "--model",
        "sonnet",
        "--model",
        "operator=haiku",
    ])
    .unwrap();
    assert_eq!(command.intent, "Sign in");
    assert_eq!(command.env.as_deref(), Some("local"));
    assert_eq!(command.device, Some(DeviceId::new("434520FE")));
    assert_eq!(command.locale, DeviceLocale::new("de_DE"));
    assert_eq!(
        command.launch_arguments,
        vec!["-crampetTestMode".to_owned()]
    );
    assert_eq!(command.flow_id, Some(FlowId::new("auth.sign-in-2")));
    assert_eq!(
        command.models(),
        BTreeMap::from([
            (AgentRole::Planner, "sonnet".to_owned()),
            (AgentRole::Operator, "haiku".to_owned()),
            (AgentRole::Synthesizer, "sonnet".to_owned()),
        ])
    );
}

#[test]
fn rejects_malformed_arguments() {
    for arguments in [
        &[][..],
        &["x", "--model", "healer=opus"],
        &["x", "--model", "operator="],
    ] {
        assert!(parse(arguments).is_err(), "{arguments:?}");
    }
}
