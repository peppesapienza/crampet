//! `crampet services` (D84).

mod support;

use crampet_cli::commands::ServicesCommand;
use crampet_cli::commands::services::service_lines;
use crampet_cli::help::UsageError;
use crampet_primitives::SystemService;
use crampet_projects::config::{Services, ServicesChange};

fn parse(command: &str, args: &[&str]) -> Result<Option<ServicesChange>, UsageError> {
    let (spec, parsed) = support::parsed(command, args)?;
    ServicesCommand::new(spec, &parsed).map(|command| command.change)
}

#[test]
fn each_subcommand_is_a_change() {
    let (push, siri) = (SystemService::Push, SystemService::Siri);
    for (command, args, change) in [
        ("crampet services list", vec![], None),
        (
            "crampet services on",
            vec!["push", "siri"],
            Some(ServicesChange::Set(vec![push, siri], true)),
        ),
        (
            "crampet services off",
            vec!["siri"],
            Some(ServicesChange::Set(vec![siri], false)),
        ),
        (
            "crampet services fast",
            vec![],
            Some(ServicesChange::Replace(Services::fast())),
        ),
        (
            "crampet services fast",
            vec!["--keep", "push"],
            Some(ServicesChange::Replace(
                Services::fast().setting(push, true),
            )),
        ),
        (
            "crampet services reset",
            vec![],
            Some(ServicesChange::Replace(Services::default())),
        ),
    ] {
        assert_eq!(parse(command, &args).unwrap(), change, "{command}");
    }
}

#[test]
fn an_unknown_service_lists_them() {
    let error = parse("crampet services off", &["sirri"]).unwrap_err();
    let UsageError::Validation(message) = error else {
        panic!("{error:?}");
    };
    assert!(message.starts_with("`sirri` isn't a system service. They are: widgets, siri, "));
}

#[test]
fn the_list_says_the_mode_and_each_service() {
    let lines = service_lines(&Services::fast().setting(SystemService::Push, true));
    assert_eq!(lines[0], "Fast mode: off, except push.");
    let row = |name: &str| {
        let row = lines
            .iter()
            .find(|line| line.contains(&format!("  {name} ")));
        row.unwrap().clone()
    };
    assert!(row("push").starts_with("  on   push "));
    assert!(row("siri").starts_with("  off  siri "));
}
