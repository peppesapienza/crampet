//! `ClaudeCodeCli` against a fake `claude` that replays stream-json lines.
//! Each test gets its own temporary directory for the config and working directories.

use crate::support;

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
fn a_claude_login_turn_runs_without_bare_or_the_parents_key() {
    // Given a login, and a parent environment holding an API key
    let directory = TempDir::new("crampet-agents");
    let cli = ClaudeCodeCli::with_runner(
        Configuration {
            config_directory: Some("/tmp/claude-config".into()),
            ..Configuration::new("/usr/local/bin/claude", Authentication::ClaudeLogin)
        },
        FakeClaude::printing(&[]),
        environment(&[("PATH", "/usr/bin"), ("ANTHROPIC_API_KEY", "sk-parent")]),
    );

    // When a turn's command is built
    let command = cli.command_for(&turn(&directory, true)).unwrap();

    // Then it isn't bare and the key stays behind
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
    // Given a `claude` that streams a whole turn
    let directory = TempDir::new("crampet-agents");
    let claude = FakeClaude::printing(&[
        stream_lines::UI_INVALIDATE,
        stream_lines::INITIALIZED,
        stream_lines::TOOL_CALL,
        stream_lines::TOOL_RESULT,
        stream_lines::RESULT,
    ]);
    let (handler, events) = recording();

    // When the turn runs
    let result = cli(&directory, &claude)
        .run(&turn(&directory, true), handler)
        .await
        .unwrap();

    // Then the result and every event arrive
    assert_eq!(result.text.as_deref(), Some("Done."));
    assert_eq!(events.lock().unwrap().len(), 5);
    // Bare, in its own directory, with nothing of the parent session's
    let command = claude.command().unwrap();
    assert_eq!(command.arguments[0], "--bare");
    assert!(!command.inherits_environment);
    assert!(!command.environment.contains_key("CLAUDECODE"));
    assert_eq!(
        command.environment["CLAUDE_CONFIG_DIR"],
        directory.join("config").to_string_lossy()
    );
    assert_eq!(command.current_directory, Some(directory.join("work")));
    // The bearer token is in a file only the owner reads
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
    let max = LoginStatus {
        email: Some("a@b.c".into()),
        plan: Some(Plan::new("max")),
        ..LoginStatus::new(true, Some(Method::CLAUDE_AI))
    };
    for (name, status, expected) in [
        (
            "signed in",
            r#"{"loggedIn":true,"authMethod":"claude.ai","configDirectory":"/x","email":"a@b.c","subscriptionType":"max"}"#,
            max,
        ),
        (
            "signed out",
            r#"{"loggedIn":false,"authMethod":"none"}"#,
            LoginStatus::new(false, None),
        ),
    ] {
        // Given what `auth status` prints
        let directory = TempDir::new("crampet-agents");
        let claude = FakeClaude::new(Script {
            status: Some(status.into()),
            ..Script::default()
        });

        // When the login is read
        let login = cli(&directory, &claude).login_status().await.unwrap();

        // Then it's decoded, from that directory
        assert_eq!(login, expected, "{name}");
        let command = claude.command().unwrap();
        assert_eq!(command.arguments, ["auth", "status", "--json"], "{name}");
        assert_eq!(
            command.environment["CLAUDE_CONFIG_DIR"],
            directory.join("config").to_string_lossy(),
            "{name}"
        );
    }
}

#[tokio::test]
async fn an_unreadable_login_status_is_backend_unavailable() {
    // Given a `claude` without `auth status`
    let directory = TempDir::new("crampet-agents");
    let claude = FakeClaude::new(Script {
        status: Some("Unknown command: auth".into()),
        ..Script::default()
    });

    // When the login is read
    let error = cli(&directory, &claude).login_status().await.unwrap_err();

    // Then the backend is unavailable
    assert_eq!(error.code, Code::AgentBackendUnavailable);
}

#[tokio::test]
async fn an_unwritable_config_directory_is_a_crampet_error() {
    // Given a file where the config directory goes
    let directory = TempDir::new("crampet-agents");
    std::fs::create_dir_all(directory.path()).unwrap();
    std::fs::write(directory.join("config"), b"").unwrap();

    // When a turn runs
    let error = cli(&directory, &FakeClaude::printing(&[]))
        .run(&turn(&directory, false), no_events())
        .await
        .unwrap_err();

    // Then it's an internal error
    assert_eq!(error.code, Code::Internal);
}

#[tokio::test]
async fn a_claude_that_cant_finish_a_turn_is_backend_unavailable() {
    for (name, script, message) in [
        (
            "exits without a result",
            Script {
                lines: vec![stream_lines::INITIALIZED.into()],
                exit_code: 1,
                ..Script::default()
            },
            "`claude` exited with status 1 without a result",
        ),
        (
            "doesn't start",
            Script {
                fails_to_start: true,
                ..Script::default()
            },
            "Can't start `claude`: `claude` failed: no such file",
        ),
    ] {
        // Given a broken `claude`
        let directory = TempDir::new("crampet-agents");
        let claude = FakeClaude::new(script);

        // When a turn runs
        let error = cli(&directory, &claude)
            .run(&turn(&directory, false), no_events())
            .await
            .unwrap_err();

        // Then it says why
        assert_eq!(error.code, Code::AgentBackendUnavailable, "{name}");
        assert_eq!(error.message, message, "{name}");
    }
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

/// A dropped `run` returns nothing, so the result printed on SIGINT reaches the event handler,
/// whose spend still counts.
#[tokio::test(start_paused = true)]
async fn cancelling_interrupts_and_keeps_the_final_result() {
    // Given a `claude` that reports its work so far on SIGINT, as Claude Code does
    let directory = TempDir::new("crampet-agents");
    let claude = FakeClaude::new(Script {
        lines: vec![stream_lines::INITIALIZED.into()],
        until_interrupted: true,
        after_interrupt: vec![stream_lines::RESULT.into()],
        ..Script::default()
    });
    let cli = cli(&directory, &claude);
    let (handler, events) = recording();
    let turn = turn(&directory, true);

    // When the turn is dropped
    assert!(
        tokio::time::timeout(Duration::from_millis(100), cli.run(&turn, handler))
            .await
            .is_err()
    );

    // Then it's interrupted and the result still arrives
    let result = tokio::time::timeout(Duration::from_secs(5), finished(&events))
        .await
        .unwrap();
    #[expect(clippy::float_cmp, reason = "parsed, never computed")]
    let cost = result.cost_usd == 0.0421;
    assert!(cost);
    assert_eq!(claude.signals(), ["SIGINT"]);
}

#[tokio::test(start_paused = true)]
async fn cancelling_escalates_when_claude_ignores_sigint() {
    // Given a `claude` that ignores SIGINT
    let directory = TempDir::new("crampet-agents");
    let claude = FakeClaude::new(Script {
        until_interrupted: true,
        ignores_interrupt: true,
        ..Script::default()
    });
    let cli = cli(&directory, &claude);
    let turn = turn(&directory, true);

    // When the turn is dropped and the grace period passes
    assert!(
        tokio::time::timeout(Duration::from_millis(100), cli.run(&turn, no_events()))
            .await
            .is_err()
    );
    tokio::time::sleep(Duration::from_millis(400)).await;

    // Then it's terminated
    assert_eq!(claude.signals(), ["SIGINT", "SIGTERM"]);
}
