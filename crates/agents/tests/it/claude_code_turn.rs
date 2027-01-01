//! `Turn`: the `claude` arguments and MCP config one turn builds.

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

fn contains_pair(arguments: &[String], pair: [&str; 2]) -> bool {
    arguments.windows(2).any(|window| window == pair)
}

/// Boundary 8: no built-in tools, and only the Crampet server's.
#[test]
fn a_device_role_turn_allows_only_crampets_tools() {
    // Given a turn with the tool server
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

    // When its arguments are built
    let arguments = turn.arguments().unwrap();

    // Then the built-in tools are off and only `mcp__crampet__*` is allowed
    // The file goes where the code joins it, with the host's separator.
    let config = Path::new(DIRECTORY).join(".crampet-mcp.json");
    assert_eq!(
        arguments,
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

#[test]
fn a_structured_turn_resumes_without_any_tools() {
    // Given a resumed turn with a schema and no tool server
    let turn = Turn {
        conversation: Conversation::Resume("s1".into()),
        system_prompt: Some(SystemPrompt::Appending("Be brief.".into())),
        output_schema: Some(r#"{"type":"object"}"#.into()),
        ..Turn::new("Classify", DIRECTORY)
    };

    // When its arguments are built
    let arguments = turn.arguments().unwrap();

    // Then it resumes, appends the prompt, and allows no tool
    assert!(arguments.starts_with(&["-p".into(), "Classify".into()]));
    for pair in [
        ["--resume", "s1"],
        ["--append-system-prompt", "Be brief."],
        ["--json-schema", r#"{"type":"object"}"#],
        ["--tools", ""],
    ] {
        assert!(contains_pair(&arguments, pair), "{pair:?}");
    }
    assert_eq!(arguments.last().unwrap(), "--strict-mcp-config");
    assert!(!arguments.contains(&"--mcp-config".into()));
}

#[test]
fn a_prompt_starting_with_a_dash_is_rejected() {
    // Given a prompt that reads as an option
    let turn = Turn::new("--help", DIRECTORY);

    // When / Then it's refused
    assert!(turn.arguments().is_err());
}

#[test]
fn printing_a_turn_or_its_configuration_never_shows_secrets() {
    // Given an API key, cloud credentials, variables and a bearer token
    let configuration = Configuration {
        variables: BTreeMap::from([("AWS_SESSION_TOKEN".to_owned(), "aws-session".to_owned())]),
        ..Configuration::new(
            "/usr/local/bin/claude",
            Authentication::ApiKey("sk-test".into()),
        )
    };
    let cloud = Authentication::CloudProvider(BTreeMap::from([(
        "AWS_SECRET_ACCESS_KEY".to_owned(),
        "aws-secret".to_owned(),
    )]));
    let turn = Turn {
        mcp_server: Some(server()),
        ..Turn::new("x", DIRECTORY)
    };

    // When they're printed every way
    let printed = [
        configuration.to_string(),
        format!("{configuration:?}"),
        format!("{configuration:#?}"),
        format!("{turn:?}"),
        format!("{turn:#?}"),
        cloud.to_string(),
        format!("{cloud:?}"),
    ];

    // Then no value shows, only the variables' names
    for text in &printed {
        for secret in ["sk-test", "secret", "aws-session"] {
            assert!(!text.contains(secret), "{secret}: {text}");
        }
    }
    assert!(cloud.to_string().contains("AWS_SECRET_ACCESS_KEY"));
    assert_eq!(
        configuration.to_string(),
        "Configuration(executable: /usr/local/bin/claude, configDirectory: nil, \
         authentication: .apiKey(<redacted>), variables: [\"AWS_SESSION_TOKEN\"])"
    );
}
