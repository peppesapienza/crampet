//! Signing in and out through `claude auth login` and `claude auth
//! logout`, against a fake `claude`.

use crate::support;

use std::collections::BTreeMap;
use std::time::Duration;

use crampet_agents::claude_code::{
    Authentication, ClaudeCodeCli, Configuration, LoginStatus, Method,
};
use crampet_primitives::error::Code;
use support::{FakeClaude, Script, TempDir};

const LOGGED_IN: &str = r#"{"loggedIn":true,"authMethod":"claude.ai"}"#;
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(600);

fn cli(directory: &TempDir, claude: &FakeClaude) -> ClaudeCodeCli {
    ClaudeCodeCli::with_runner(
        Configuration {
            config_directory: Some(directory.path().to_owned()),
            ..Configuration::new("/usr/local/bin/claude", Authentication::ClaudeLogin)
        },
        claude.clone(),
        BTreeMap::from([("PATH".to_owned(), "/usr/bin".to_owned())]),
    )
}

fn arguments(claude: &FakeClaude) -> Vec<Vec<String>> {
    claude
        .commands()
        .into_iter()
        .map(|command| command.arguments)
        .collect()
}

#[tokio::test]
async fn signing_in_reports_the_login_it_made() {
    // Given a `claude` whose sign-in succeeds
    let directory = TempDir::new("crampet-signin");
    let claude = FakeClaude::new(Script {
        status: Some(LOGGED_IN.into()),
        ..Script::default()
    });

    // When signing in
    let login = cli(&directory, &claude)
        .sign_in(SIGN_IN_TIMEOUT)
        .await
        .unwrap();

    // Then the login is read back from its own config directory
    assert_eq!(login, LoginStatus::new(true, Some(Method::CLAUDE_AI)));
    assert_eq!(
        arguments(&claude),
        [vec!["auth", "login"], vec!["auth", "status", "--json"]]
    );
    let environment = &claude.commands()[0].environment;
    assert!(environment["CLAUDE_CONFIG_DIR"].contains("crampet-signin-"));
    assert!(!environment.contains_key("ANTHROPIC_API_KEY"));
}

#[tokio::test]
async fn a_sign_in_that_fails_says_why() {
    // Given a sign-in that exits with an error
    let directory = TempDir::new("crampet-signin");
    let claude = FakeClaude::new(Script {
        status: Some(LOGGED_IN.into()),
        sign_in_exit_code: 1,
        ..Script::default()
    });
    let cli = cli(&directory, &claude);

    // When signing in
    let error = cli.sign_in(SIGN_IN_TIMEOUT).await.unwrap_err();

    // Then the error says why, and no status is read
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert_eq!(
        error.message,
        "`claude auth login` exited with status 1: login failed"
    );
    assert!(
        error
            .hint
            .unwrap()
            .contains(&cli.configuration.login_command())
    );
    assert_eq!(claude.commands().len(), 1);
}

#[tokio::test]
async fn a_sign_out_that_fails_says_why() {
    // Given a sign-out that exits with an error
    let directory = TempDir::new("crampet-signin");
    let claude = FakeClaude::new(Script {
        sign_in_exit_code: 1,
        ..Script::default()
    });

    // When signing out
    let error = cli(&directory, &claude).sign_out().await.unwrap_err();

    // Then the error says why
    assert_eq!(
        error.message,
        "`claude auth logout` exited with status 1: login failed"
    );
}
