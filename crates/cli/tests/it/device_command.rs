//! `crampet device`: its options, the lines typed at its prompt and what it prints.

use crate::support;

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
fn device_without_options_uses_the_current_project() {
    // When / Then nothing but the project folder is set
    assert_eq!(
        parse(&[]).unwrap(),
        DeviceCommand {
            project: folder("."),
            ..DeviceCommand::default()
        }
    );
}

#[test]
fn every_device_option_maps_to_the_command() {
    // When every option is given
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

    // Then each reaches its field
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
fn malformed_device_arguments_are_refused() {
    // Given a bad locale, a missing value and a positional
    for arguments in [
        &["--locale", "German"][..],
        &["--device-id"],
        &["positional"],
    ] {
        // When / Then each is refused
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
fn a_line_reads_as_a_command_or_a_tool_call() {
    // Given lines typed at the prompt
    for (line, expected) in [
        ("", DeviceInput::Empty),
        ("   ", DeviceInput::Empty),
        ("quit", DeviceInput::Quit),
        (" exit ", DeviceInput::Quit),
        ("tools", DeviceInput::Tools),
        ("help", DeviceInput::Help { tool: None }),
        (
            "help tap",
            DeviceInput::Help {
                tool: Some("tap".to_owned()),
            },
        ),
        ("observe", call("observe", "")),
        (r#"tap {"ref": "e3"}"#, call("tap", r#"{"ref": "e3"}"#)),
        (
            r#"fill   {"ref":"e2","text":"two words"}"#,
            call("fill", r#"{"ref":"e2","text":"two words"}"#),
        ),
    ] {
        // When / Then it reads as that input
        assert_eq!(input(line), expected, "{line:?}");
    }
}

#[test]
fn name_value_pairs_become_a_json_object() {
    // When a tool is called with `name=value` pairs
    let DeviceInput::Call { tool, arguments } =
        input("wait_for text=Home timeout_ms=500 settle=true ref=e12")
    else {
        panic!("not a call");
    };

    // Then numbers and booleans are typed, a ref stays a string
    assert_eq!(tool, "wait_for");
    let object: Value = serde_json::from_str(&arguments).unwrap();
    assert_eq!(object["text"], Value::from("Home"));
    assert_eq!(object["timeout_ms"], Value::from(500));
    assert_eq!(object["settle"], Value::from(true));
    // `e12` isn't a number, so it stays the string a ref is.
    assert_eq!(object["ref"], Value::from("e12"));
}

#[test]
fn a_malformed_line_is_refused() {
    // Given a bare ref, a nameless pair and bad tool names
    for line in ["tap e3", "tap =x", "1tap", "tap-it", "{}"] {
        // When / Then each is refused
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
fn the_tool_list_shows_each_first_sentence() {
    // Given two tools with long descriptions
    let tools = [
        tool("observe", "Returns the screen.\nMore.", "{}"),
        tool("tap", "Taps by\nref. Then.", "{}"),
    ];

    // When / Then one line each, aligned
    assert_eq!(
        listing(&tools),
        "observe  Returns the screen\ntap      Taps by ref"
    );
}

#[test]
fn help_for_a_tool_gives_its_description_and_schema() {
    // Given one tool
    let tools = [tool("tap", "Taps.", "{S}")];

    // When / Then a known name prints, an unknown one is refused
    assert_eq!(tool_help(&tools, Some("tap")).unwrap(), "Taps.\n{S}");
    assert!(tool_help(&tools, Some("nope")).is_err());
}
