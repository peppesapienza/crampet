//! `ClaudeCodeCLITests`: `ClaudeCodeCli` against a fake `claude` that replays stream-json lines.
//! Each test gets its own temporary directory for the config and working directories.

mod support;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crampet_agents::claude_code::{
    Authentication, ClaudeCodeCli, Configuration, LoginStatus, McpServer, Method, Plan, Turn,
};
use crampet_agents::{ClaudeCodeEvent, ClaudeCodeResult, EventHandler, no_events};
use crampet_primitives::error::Code;
use support::{FakeClaude, Script, TempDir, stream_lines};

fn environment(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|&(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

fn cli(directory: &TempDir, claude: &FakeClaude) -> ClaudeCodeCli {
    ClaudeCodeCli::with_runner(
        Configuration {
            config_directory: Some(directory.join("config")),
            interrupt_grace_period: Duration::from_millis(200),
            ..Configuration::new(
                "/usr/local/bin/claude",
                Authentication::ApiKey("sk-test".into()),
            )
        },
        claude.clone(),
        environment(&[("PATH", "/usr/bin"), ("CLAUDECODE", "1")]),
    )
}

fn turn(directory: &TempDir, tools: bool) -> Turn {
    Turn {
        mcp_server: tools.then(|| McpServer::new("http://127.0.0.1:1/mcp/a", "secret")),
        ..Turn::new("Log in", directory.join("work"))
    }
}

/// A handler that keeps every event.
fn recording() -> (EventHandler, Arc<Mutex<Vec<ClaudeCodeEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&events);
    let handler: EventHandler = Arc::new(move |event| {
        kept.lock().unwrap().push(event);
        Box::pin(async {})
    });
    (handler, events)
}

#[test]
fn api_key_turns_run_bare() {
    let directory = TempDir::new("crampet-agents");
    let command = cli(&directory, &FakeClaude::printing(&[]))
        .command_for(&turn(&directory, true))
        .unwrap();
    assert_eq!(command.arguments[..3], ["--bare", "-p", "Log in"]);
}

#[test]
fn claude_login_turns_run_without_bare_and_without_credentials() {
    let directory = TempDir::new("crampet-agents");
    let cli = ClaudeCodeCli::with_runner(
        Configuration {
            config_directory: Some("/tmp/claude-config".into()),
            ..Configuration::new("/usr/local/bin/claude", Authentication::ClaudeLogin)
        },
        FakeClaude::printing(&[]),
        environment(&[("PATH", "/usr/bin"), ("ANTHROPIC_API_KEY", "sk-parent")]),
    );
    let command = cli.command_for(&turn(&directory, true)).unwrap();
    assert_eq!(command.arguments[..2], ["-p", "Log in"]);
    assert_eq!(
        command.environment,
        environment(&[
            ("PATH", "/usr/bin"),
            ("CLAUDE_CONFIG_DIR", "/tmp/claude-config")
        ])
    );
}

#[tokio::test]
async fn runs_a_turn_to_its_result() {
    let directory = TempDir::new("crampet-agents");
    let claude = FakeClaude::printing(&[
        stream_lines::UI_INVALIDATE,
        stream_lines::INITIALIZED,
        stream_lines::TOOL_CALL,
        stream_lines::TOOL_RESULT,
        stream_lines::RESULT,
    ]);
    let (handler, events) = recording();
    let result = cli(&directory, &claude)
        .run(&turn(&directory, true), handler)
        .await
        .unwrap();

    assert_eq!(result.text.as_deref(), Some("Done."));
    let command = claude.command().unwrap();
    assert_eq!(command.arguments[0], "--bare");
    assert_eq!(events.lock().unwrap().len(), 5);
    assert!(!command.inherits_environment);
    assert!(!command.environment.contains_key("CLAUDECODE"));
    assert_eq!(
        command.environment["CLAUDE_CONFIG_DIR"],
        directory.join("config").to_string_lossy()
    );
    assert_eq!(command.current_directory, Some(directory.join("work")));

    let config = directory.join("work/.crampet-mcp.json");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&config).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert!(
        std::fs::read_to_string(&config)
            .unwrap()
            .contains("Bearer secret")
    );
}

#[tokio::test]
async fn reads_the_login_of_its_config_directory() {
    let directory = TempDir::new("crampet-agents");
    let claude = FakeClaude::new(Script {
        status: Some(
            r#"{"loggedIn":true,"authMethod":"claude.ai","configDirectory":"/x","email":"a@b.c","subscriptionType":"max"}"#
                .into(),
        ),
        ..Script::default()
    });
    let login = cli(&directory, &claude).login_status().await.unwrap();
    assert_eq!(
        login,
        LoginStatus {
            email: Some("a@b.c".into()),
            plan: Some(Plan::new("max")),
            ..LoginStatus::new(true, Some(Method::CLAUDE_AI))
        }
    );
    assert_eq!(login.plan.unwrap().title(), "Claude Max");
    let command = claude.command().unwrap();
    assert_eq!(command.arguments, ["auth", "status", "--json"]);
    assert_eq!(
        command.environment["CLAUDE_CONFIG_DIR"],
        directory.join("config").to_string_lossy()
    );
}

#[tokio::test]
async fn no_login_has_no_method() {
    let directory = TempDir::new("crampet-agents");
    let claude = FakeClaude::new(Script {
        status: Some(r#"{"loggedIn":false,"authMethod":"none"}"#.into()),
        ..Script::default()
    });
    assert_eq!(
        cli(&directory, &claude).login_status().await.unwrap(),
        LoginStatus::new(false, None)
    );
}

#[tokio::test]
async fn unreadable_login_status_is_backend_unavailable() {
    let directory = TempDir::new("crampet-agents");
    let claude = FakeClaude::new(Script {
        status: Some("Unknown command: auth".into()),
        ..Script::default()
    });
    let error = cli(&directory, &claude).login_status().await.unwrap_err();
    assert_eq!(error.code, Code::AgentBackendUnavailable);
}

#[tokio::test]
async fn unwritable_config_directory_is_a_crampet_error() {
    let directory = TempDir::new("crampet-agents");
    std::fs::create_dir_all(directory.path()).unwrap();
    std::fs::write(directory.join("config"), b"").unwrap(); // a file where the directory goes
    let error = cli(&directory, &FakeClaude::printing(&[]))
        .run(&turn(&directory, false), no_events())
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Internal);
}

#[tokio::test]
async fn exit_without_a_result_is_backend_unavailable() {
    let directory = TempDir::new("crampet-agents");
    let claude = FakeClaude::new(Script {
        lines: vec![stream_lines::INITIALIZED.into()],
        exit_code: 1,
        ..Script::default()
    });
    let error = cli(&directory, &claude)
        .run(&turn(&directory, false), no_events())
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert_eq!(
        error.message,
        "`claude` exited with status 1 without a result"
    );
}

#[tokio::test]
async fn missing_executable_is_backend_unavailable() {
    let directory = TempDir::new("crampet-agents");
    let claude = FakeClaude::new(Script {
        fails_to_start: true,
        ..Script::default()
    });
    let error = cli(&directory, &claude)
        .run(&turn(&directory, false), no_events())
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert_eq!(
        error.message,
        "Can't start `claude`: `claude` failed: no such file"
    );
}

/// The finished result `events` saw, once it arrives.
async fn finished(events: &Mutex<Vec<ClaudeCodeEvent>>) -> ClaudeCodeResult {
    loop {
        let result = events.lock().unwrap().iter().find_map(|event| match event {
            ClaudeCodeEvent::Finished(result) => Some(result.clone()),
            _ => None,
        });
        if let Some(result) = result {
            return result;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Swift's cancelled `run` returns the result Claude Code printed on SIGINT; a dropped Rust
/// future returns nothing, so the result reaches the event handler, whose spend still counts.
#[tokio::test]
async fn cancelling_interrupts_and_keeps_the_final_result() {
    let directory = TempDir::new("crampet-agents");
    // Like Claude Code: on SIGINT it reports a result for the work done so far, then exits.
    let claude = FakeClaude::new(Script {
        lines: vec![stream_lines::INITIALIZED.into()],
        until_interrupted: true,
        after_interrupt: vec![stream_lines::RESULT.into()],
        ..Script::default()
    });
    let cli = cli(&directory, &claude);
    let (handler, events) = recording();
    let turn = turn(&directory, true);
    let running = cli.run(&turn, handler);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), running)
            .await
            .is_err()
    );

    let result = tokio::time::timeout(Duration::from_secs(5), finished(&events))
        .await
        .unwrap();
    #[expect(clippy::float_cmp, reason = "parsed, never computed")]
    let cost = result.cost_usd == 0.0421;
    assert!(cost);
    assert_eq!(claude.signals(), ["SIGINT"]);
}

#[tokio::test]
async fn cancelling_escalates_when_claude_ignores_sigint() {
    let directory = TempDir::new("crampet-agents");
    let claude = FakeClaude::new(Script {
        until_interrupted: true,
        ignores_interrupt: true,
        ..Script::default()
    });
    let cli = cli(&directory, &claude);
    let turn = turn(&directory, true);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), cli.run(&turn, no_events()))
            .await
            .is_err()
    );
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(claude.signals(), ["SIGINT", "SIGTERM"]);
}
