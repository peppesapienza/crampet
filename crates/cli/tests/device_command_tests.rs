//! `DeviceCommandTests.swift`. The prompt's output tests (`theToolListGivesEachFirstSentence`,
//! `helpNamesATool`) run over `device_input::Tool`; the workbench they list comes with the agents'
//! device tools (M6).

mod support;

use serde_json::Value;

use crampet_cli::commands::{DeviceCommand, folder};
use crampet_cli::device_input::{DeviceInput, Tool, listing, tool_help};
use crampet_cli::help::UsageError;
use crampet_device::{DeviceId, DeviceLocale};

fn parse(args: &[&str]) -> Result<DeviceCommand, UsageError> {
    let (spec, parsed) = support::parsed("crampet device", args)?;
    DeviceCommand::new(spec, &parsed)
}

// Options

#[test]
fn no_options_is_a_default_request() {
    assert_eq!(
        parse(&[]).unwrap(),
        DeviceCommand {
            project: folder("."),
            ..DeviceCommand::default()
        }
    );
}

#[test]
fn each_option_maps_to_the_request() {
    let command = parse(&[
        "--env",
        "local",
        "--locale",
        "de-DE",
        "--device-id",
        "434520FE",
        "--launch-arg",
        "-crampetSkipLogin",
        "--launch-arg",
        "-crampetDisableAnimations",
    ])
    .unwrap();
    assert_eq!(
        command,
        DeviceCommand {
            env: Some("local".to_owned()),
            locale: DeviceLocale::new("de_DE"),
            device: Some(DeviceId::new("434520FE")),
            launch_arguments: vec![
                "-crampetSkipLogin".to_owned(),
                "-crampetDisableAnimations".to_owned()
            ],
            project: folder("."),
        }
    );
}

#[test]
fn rejects_malformed_arguments() {
    for arguments in [
        &["--locale", "German"][..],
        &["--device-id"],
        &["positional"],
    ] {
        assert!(parse(arguments).is_err(), "{arguments:?}");
    }
}

// Lines

fn input(line: &str) -> DeviceInput {
    DeviceInput::new(line).unwrap()
}

fn call(tool: &str, arguments: &str) -> DeviceInput {
    DeviceInput::Call {
        tool: tool.to_owned(),
        arguments: arguments.to_owned(),
    }
}

#[test]
fn commands_and_blank_lines() {
    assert_eq!(input(""), DeviceInput::Empty);
    assert_eq!(input("   "), DeviceInput::Empty);
    assert_eq!(input("quit"), DeviceInput::Quit);
    assert_eq!(input(" exit "), DeviceInput::Quit);
    assert_eq!(input("tools"), DeviceInput::Tools);
    assert_eq!(input("help"), DeviceInput::Help { tool: None });
    assert_eq!(
        input("help tap"),
        DeviceInput::Help {
            tool: Some("tap".to_owned())
        }
    );
}

#[test]
fn a_tool_with_no_arguments_or_json_arguments() {
    assert_eq!(input("observe"), call("observe", ""));
    assert_eq!(
        input(r#"tap {"ref": "e3"}"#),
        call("tap", r#"{"ref": "e3"}"#)
    );
    assert_eq!(
        input(r#"fill   {"ref":"e2","text":"two words"}"#),
        call("fill", r#"{"ref":"e2","text":"two words"}"#)
    );
}

#[test]
fn name_value_pairs_become_a_json_object() {
    let DeviceInput::Call { tool, arguments } =
        input("wait_for text=Home timeout_ms=500 settle=true ref=e12")
    else {
        panic!("not a call");
    };
    assert_eq!(tool, "wait_for");
    let object: Value = serde_json::from_str(&arguments).unwrap();
    assert_eq!(object["text"], Value::from("Home"));
    assert_eq!(object["timeout_ms"], Value::from(500));
    assert_eq!(object["settle"], Value::from(true));
    // `e12` isn't a number, so it stays the string a ref is.
    assert_eq!(object["ref"], Value::from("e12"));
}

#[test]
fn rejects_a_malformed_line() {
    for line in ["tap e3", "tap =x", "1tap", "tap-it", "{}"] {
        assert!(DeviceInput::new(line).is_err(), "{line}");
    }
}

// Output

fn tool(name: &str, description: &str, schema: &str) -> Tool {
    Tool {
        name: name.to_owned(),
        description: description.to_owned(),
        input_schema: schema.to_owned(),
    }
}

#[test]
fn the_tool_list_gives_each_first_sentence() {
    let tools = [
        tool("observe", "Returns the screen.\nMore.", "{}"),
        tool("tap", "Taps by\nref. Then.", "{}"),
    ];
    assert_eq!(
        listing(&tools),
        "observe  Returns the screen\ntap      Taps by ref"
    );
}

#[test]
fn help_names_a_tool() {
    let tools = [tool("tap", "Taps.", "{S}")];
    assert_eq!(tool_help(&tools, Some("tap")).unwrap(), "Taps.\n{S}");
    assert!(tool_help(&tools, Some("nope")).is_err());
}
