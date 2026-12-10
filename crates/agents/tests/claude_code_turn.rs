//! `ClaudeCodeTurnTests`.

use std::collections::BTreeMap;
use std::path::Path;

use crampet_agents::claude_code::{
    Authentication, Configuration, Conversation, McpServer, SystemPrompt, Turn,
};
use uuid::Uuid;

const DIRECTORY: &str = "/tmp/session";

fn server() -> McpServer {
    McpServer::new("http://127.0.0.1:5000/mcp/abc", "secret")
}

#[test]
fn device_role_arguments() {
    let id = Uuid::parse_str("6F9619FF-8B86-D011-B42D-00C04FC964FF").unwrap();
    let turn = Turn {
        conversation: Conversation::New(id),
        model: Some("claude-opus-5".into()),
        system_prompt: Some(SystemPrompt::Replacing("You are the Operator.".into())),
        mcp_server: Some(server()),
        max_budget_usd: Some(5.0),
        max_turns: Some(80),
        ..Turn::new("Log in", DIRECTORY)
    };
    // The file goes where the code joins it, with the host's separator.
    let config = Path::new(DIRECTORY).join(".crampet-mcp.json");
    assert_eq!(
        turn.arguments().unwrap(),
        [
            "-p",
            "Log in",
            "--output-format",
            "stream-json",
            "--verbose",
            "--permission-mode",
            "dontAsk",
            "--tools",
            "",
            "--session-id",
            "6f9619ff-8b86-d011-b42d-00c04fc964ff",
            "--model",
            "claude-opus-5",
            "--system-prompt",
            "You are the Operator.",
            "--max-budget-usd",
            "5.0",
            "--max-turns",
            "80",
            "--strict-mcp-config",
            "--mcp-config",
            &config.to_string_lossy(),
            "--allowedTools",
            "mcp__crampet__*",
        ]
    );
}

fn contains_pair(arguments: &[String], pair: [&str; 2]) -> bool {
    arguments.windows(2).any(|window| window == pair)
}

#[test]
fn structured_role_resumes_without_tools() {
    let turn = Turn {
        conversation: Conversation::Resume("s1".into()),
        system_prompt: Some(SystemPrompt::Appending("Be brief.".into())),
        output_schema: Some(r#"{"type":"object"}"#.into()),
        ..Turn::new("Classify", DIRECTORY)
    };
    let arguments = turn.arguments().unwrap();
    assert!(arguments.starts_with(&["-p".into(), "Classify".into()]));
    assert!(contains_pair(&arguments, ["--resume", "s1"]));
    assert!(contains_pair(
        &arguments,
        ["--append-system-prompt", "Be brief."]
    ));
    assert!(contains_pair(
        &arguments,
        ["--json-schema", r#"{"type":"object"}"#]
    ));
    assert!(contains_pair(&arguments, ["--tools", ""]));
    assert_eq!(arguments.last().unwrap(), "--strict-mcp-config");
    assert!(!arguments.contains(&"--mcp-config".into()));
}

#[test]
fn printing_never_shows_secrets() {
    let configuration = Configuration::new(
        "/usr/local/bin/claude",
        Authentication::ApiKey("sk-test".into()),
    );
    let cloud = Authentication::CloudProvider(BTreeMap::from([(
        "AWS_SECRET_ACCESS_KEY".to_owned(),
        "aws".to_owned(),
    )]));
    let turn = Turn {
        mcp_server: Some(server()),
        ..Turn::new("x", DIRECTORY)
    };
    let printed = [
        configuration.to_string(),
        format!("{configuration:?}"),
        format!("{configuration:#?}"),
        format!("{turn:?}"),
        format!("{turn:#?}"),
        cloud.to_string(),
        format!("{cloud:?}"),
    ];
    for text in &printed {
        assert!(
            !text.contains("sk-test") && !text.contains("secret"),
            "{text}"
        );
    }
    let cloud = cloud.to_string();
    assert!(cloud.contains("AWS_SECRET_ACCESS_KEY") && !cloud.contains("aws\""));
}

#[test]
fn prompts_starting_with_a_dash_are_rejected() {
    assert!(Turn::new("--help", DIRECTORY).arguments().is_err());
}

#[test]
fn mcp_config_carries_the_bearer_token() {
    let turn = Turn {
        mcp_server: Some(server()),
        ..Turn::new("x", DIRECTORY)
    };
    assert_eq!(
        String::from_utf8(turn.mcp_config().unwrap()).unwrap(),
        r#"{"mcpServers":{"crampet":{"headers":{"Authorization":"Bearer secret"},"type":"http","url":"http://127.0.0.1:5000/mcp/abc"}}}"#
    );
}
