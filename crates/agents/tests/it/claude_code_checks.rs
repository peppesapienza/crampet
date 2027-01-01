//! What `doctor` asks Claude Code, `version()` and
//! `check_authentication()`, against a fake `claude`.

use crate::support;

use std::collections::BTreeMap;
use std::time::Duration;

use crampet_agents::claude_code::{
    Authentication, ClaudeCodeCli, Configuration, LoginStatus, Method,
};
use crampet_primitives::error::Code;
use support::{FakeClaude, Script, TempDir, stream_lines};

const LOGGED_IN: &str = r#"{"loggedIn":true,"authMethod":"claude.ai"}"#;
const CHECK_TIMEOUT: Duration = Duration::from_secs(90);

fn cli(directory: &TempDir, claude: &FakeClaude, authentication: Authentication) -> ClaudeCodeCli {
    ClaudeCodeCli::with_runner(
        Configuration {
            config_directory: Some(directory.join("config")),
            interrupt_grace_period: Duration::from_millis(200),
            ..Configuration::new("/usr/local/bin/claude", authentication)
        },
        claude.clone(),
        BTreeMap::from([("PATH".to_owned(), "/usr/bin".to_owned())]),
    )
}

fn script(lines: &[&str], status: Option<&str>) -> FakeClaude {
    FakeClaude::new(Script {
        lines: lines.iter().map(|&line| line.to_owned()).collect(),
        status: status.map(Into::into),
        ..Script::default()
    })
}

#[tokio::test]
async fn the_version_is_the_first_word() {
    // Given what `--version` prints
    let directory = TempDir::new("crampet-checks");
    let claude = FakeClaude::new(Script {
        version: Some("2.1.289 (Claude Code)\n".into()),
        ..Script::default()
    });

    // When the version is asked for
    let version = cli(&directory, &claude, Authentication::ClaudeLogin)
        .version()
        .await
        .unwrap();

    // Then it's the number alone
    assert_eq!(version, "2.1.289");
}

#[tokio::test]
async fn a_claude_with_no_readable_version_is_backend_unavailable() {
    for (name, version) in [
        ("prints usage", Some("Usage: claude [options]")),
        ("doesn't run", None),
    ] {
        // Given a `claude` that isn't one
        let directory = TempDir::new("crampet-checks");
        let claude = FakeClaude::new(Script {
            version: version.map(Into::into),
            ..Script::default()
        });

        // When the version is asked for
        let error = cli(&directory, &claude, Authentication::ClaudeLogin)
            .version()
            .await
            .unwrap_err();

        // Then the backend is unavailable
        assert_eq!(error.code, Code::AgentBackendUnavailable, "{name}");
        if version.is_none() {
            assert_eq!(
                error.hint.as_deref(),
                Some("Install Claude Code, or check it runs"),
                "{name}"
            );
        }
    }
}

#[tokio::test]
async fn a_check_that_gets_an_answer_passes() {
    for (name, authentication, status, expected) in [
        (
            "login",
            Authentication::ClaudeLogin,
            Some(LOGGED_IN),
            Some(LoginStatus::new(true, Some(Method::CLAUDE_AI))),
        ),
        // `auth status` has nothing to say about a key: the fake would fail it.
        (
            "api key",
            Authentication::ApiKey("sk-test".into()),
            None,
            None,
        ),
    ] {
        // Given an authentication that works
        let directory = TempDir::new("crampet-checks");
        let claude = script(&[stream_lines::INITIALIZED, stream_lines::RESULT], status);

        // When it's checked
        let login = cli(&directory, &claude, authentication)
            .check_authentication(CHECK_TIMEOUT)
            .await
            .unwrap();

        // Then it passes, with the login if there is one
        assert_eq!(login, expected, "{name}");
    }
}

#[tokio::test]
async fn no_login_says_how_to_sign_in_without_a_request() {
    // Given a signed-out `claude`
    let directory = TempDir::new("crampet-checks");
    let claude = script(&[stream_lines::RESULT], Some(r#"{"loggedIn":false}"#));
    let cli = cli(&directory, &claude, Authentication::ClaudeLogin);

    // When the authentication is checked
    let error = cli.check_authentication(CHECK_TIMEOUT).await.unwrap_err();

    // Then the hint signs in, and nothing was sent to the model
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert!(
        error
            .hint
            .unwrap()
            .contains(&cli.configuration.login_command())
    );
    assert_eq!(
        claude.command().unwrap().arguments,
        ["auth", "status", "--json"]
    );
}

/// S5, finding 4: `auth status` says logged in, but the login has expired.
#[tokio::test]
async fn an_expired_login_says_to_sign_in_again() {
    // Given a login that `auth status` accepts and the API refuses
    let directory = TempDir::new("crampet-checks");
    let claude = script(&[stream_lines::NOT_LOGGED_IN], Some(LOGGED_IN));
    let cli = cli(&directory, &claude, Authentication::ClaudeLogin);

    // When the authentication is checked
    let error = cli.check_authentication(CHECK_TIMEOUT).await.unwrap_err();

    // Then the hint signs in again
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert!(error.message.contains("Not logged in"));
    assert_eq!(
        error.hint.unwrap(),
        format!("Sign in again with `{}`", cli.configuration.login_command())
    );
}

#[tokio::test]
async fn a_rejected_api_key_says_to_check_it() {
    // Given a key the API refuses
    let directory = TempDir::new("crampet-checks");
    let claude = script(&[stream_lines::NOT_LOGGED_IN], None);

    // When it's checked
    let error = cli(&directory, &claude, Authentication::ApiKey("sk-bad".into()))
        .check_authentication(CHECK_TIMEOUT)
        .await
        .unwrap_err();

    // Then the hint is about the key
    assert!(error.hint.unwrap().starts_with("Check the API key"));
}

#[tokio::test(start_paused = true)]
async fn a_request_that_hangs_times_out_and_is_interrupted() {
    // Given a `claude` that never answers
    let directory = TempDir::new("crampet-checks");
    let claude = FakeClaude::new(Script {
        until_interrupted: true,
        status: Some(LOGGED_IN.into()),
        ..Script::default()
    });

    // When the check's time runs out
    let error = cli(&directory, &claude, Authentication::ClaudeLogin)
        .check_authentication(Duration::from_millis(100))
        .await
        .unwrap_err();

    // Then it times out and the process is interrupted
    assert_eq!(error.code, Code::Timeout);
    assert_eq!(
        error.message,
        "Claude Code didn't answer within 0.1 seconds"
    );
    // The stop runs on its own task once the turn is dropped.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(claude.signals().first().copied(), Some("SIGINT"));
}
