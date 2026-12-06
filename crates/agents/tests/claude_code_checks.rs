//! `ClaudeCodeChecksTests`: what `doctor` asks Claude Code, `version()` and
//! `check_authentication()`, against a fake `claude`.

mod support;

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
async fn version_is_the_first_word() {
    let directory = TempDir::new("crampet-checks");
    let claude = FakeClaude::new(Script {
        version: Some("2.1.289 (Claude Code)\n".into()),
        ..Script::default()
    });
    let version = cli(&directory, &claude, Authentication::ClaudeLogin)
        .version()
        .await
        .unwrap();
    assert_eq!(version, "2.1.289");
}

#[tokio::test]
async fn version_that_isnt_one_is_backend_unavailable() {
    let directory = TempDir::new("crampet-checks");
    let claude = FakeClaude::new(Script {
        version: Some("Usage: claude [options]".into()),
        ..Script::default()
    });
    let error = cli(&directory, &claude, Authentication::ClaudeLogin)
        .version()
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::AgentBackendUnavailable);
}

#[tokio::test]
async fn claude_that_doesnt_run_has_no_version() {
    let directory = TempDir::new("crampet-checks");
    let error = cli(
        &directory,
        &FakeClaude::printing(&[]),
        Authentication::ClaudeLogin,
    )
    .version()
    .await
    .unwrap_err();
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert_eq!(
        error.hint.as_deref(),
        Some("Install Claude Code, or check it runs")
    );
}

#[test]
fn an_api_key_in_the_environment_comes_first() {
    let authentication = |key: Option<&str>| {
        let environment: BTreeMap<String, String> = key
            .map(|key| ("ANTHROPIC_API_KEY".to_owned(), key.to_owned()))
            .into_iter()
            .collect();
        Authentication::from_environment(&environment, None)
    };
    assert_eq!(
        authentication(Some("sk-1")),
        Authentication::ApiKey("sk-1".into())
    );
    assert_eq!(authentication(Some("")), Authentication::ClaudeLogin);
    assert_eq!(authentication(None), Authentication::ClaudeLogin);
}

#[tokio::test]
async fn a_login_that_answers_passes() {
    let directory = TempDir::new("crampet-checks");
    let claude = script(
        &[stream_lines::INITIALIZED, stream_lines::RESULT],
        Some(LOGGED_IN),
    );
    let login = cli(&directory, &claude, Authentication::ClaudeLogin)
        .check_authentication(CHECK_TIMEOUT)
        .await
        .unwrap();
    assert_eq!(login, Some(LoginStatus::new(true, Some(Method::CLAUDE_AI))));
    let command = claude.command().unwrap();
    assert_eq!(
        command.arguments[..2],
        ["-p", "Answer with the single word OK."]
    );
    assert!(command.arguments.contains(&"haiku".to_owned()));
}

#[tokio::test]
async fn an_api_key_is_checked_without_auth_status() {
    let directory = TempDir::new("crampet-checks");
    let claude = script(&[stream_lines::INITIALIZED, stream_lines::RESULT], None);
    let login = cli(
        &directory,
        &claude,
        Authentication::ApiKey("sk-test".into()),
    )
    .check_authentication(CHECK_TIMEOUT)
    .await
    .unwrap();
    assert_eq!(login, None);
    assert_eq!(claude.command().unwrap().arguments[0], "--bare");
}

#[tokio::test]
async fn no_login_says_how_to_sign_in_without_a_request() {
    let directory = TempDir::new("crampet-checks");
    let claude = script(&[stream_lines::RESULT], Some(r#"{"loggedIn":false}"#));
    let cli = cli(&directory, &claude, Authentication::ClaudeLogin);
    let error = cli.check_authentication(CHECK_TIMEOUT).await.unwrap_err();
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
    let directory = TempDir::new("crampet-checks");
    let claude = script(&[stream_lines::NOT_LOGGED_IN], Some(LOGGED_IN));
    let cli = cli(&directory, &claude, Authentication::ClaudeLogin);
    let error = cli.check_authentication(CHECK_TIMEOUT).await.unwrap_err();
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert!(error.message.contains("Not logged in"));
    assert_eq!(
        error.hint.unwrap(),
        format!("Sign in again with `{}`", cli.configuration.login_command())
    );
}

#[tokio::test]
async fn a_rejected_api_key_says_to_check_it() {
    let directory = TempDir::new("crampet-checks");
    let claude = script(&[stream_lines::NOT_LOGGED_IN], None);
    let error = cli(&directory, &claude, Authentication::ApiKey("sk-bad".into()))
        .check_authentication(CHECK_TIMEOUT)
        .await
        .unwrap_err();
    assert!(error.hint.unwrap().starts_with("Check the API key"));
}

#[tokio::test]
async fn a_request_that_hangs_times_out_and_is_interrupted() {
    let directory = TempDir::new("crampet-checks");
    let claude = FakeClaude::new(Script {
        until_interrupted: true,
        status: Some(LOGGED_IN.into()),
        ..Script::default()
    });
    let error = cli(&directory, &claude, Authentication::ClaudeLogin)
        .check_authentication(Duration::from_millis(100))
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::Timeout);
    assert_eq!(
        error.message,
        "Claude Code didn't answer within 0.1 seconds"
    );
    // The stop runs on its own task once the turn is dropped.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(claude.signals().first().copied(), Some("SIGINT"));
}
