//! `LoginShellTests`: reading the login shell's agent variables (ADR-0017).

mod support;

use std::collections::BTreeMap;

use crampet_agents::{LoginShell, LoginShellReading};
use crampet_processes::ProcessRunner;

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|&(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

#[test]
fn only_agent_variables_after_the_marker_are_kept() {
    let output = format!(
        "Welcome! AWS_REGION=printed-by-the-profile\n{}AWS_REGION=eu-west-1\0ANTHROPIC_API_KEY=sk=with=equals\0GITHUB_TOKEN=x\0PATH=/bin\0",
        LoginShell::MARKER
    );
    assert_eq!(
        LoginShell::agent_variables_in(&output),
        map(&[
            ("AWS_REGION", "eu-west-1"),
            ("ANTHROPIC_API_KEY", "sk=with=equals")
        ])
    );
}

#[test]
fn no_marker_is_no_variables() {
    assert!(LoginShell::agent_variables_in("ANTHROPIC_API_KEY=sk\0").is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn a_real_shell_is_read_once_until_refreshed() {
    let home = support::TempDir::new("crampet-shell");
    std::fs::create_dir_all(home.path()).unwrap();
    let profile = home.join(".profile");
    std::fs::write(&profile, "export AWS_REGION=eu-west-1\nexport OTHER=x\n").unwrap();
    let shell = LoginShell::with_runner(
        ProcessRunner::default(),
        map(&[
            ("SHELL", "/bin/sh"),
            ("HOME", &home.path().to_string_lossy()),
            ("PATH", "/usr/bin:/bin"),
        ]),
    );
    assert_eq!(
        shell.agent_variables(false).await,
        map(&[("AWS_REGION", "eu-west-1")])
    );

    std::fs::write(&profile, "export AWS_REGION=us-east-1\n").unwrap();
    assert_eq!(
        shell.agent_variables(false).await,
        map(&[("AWS_REGION", "eu-west-1")])
    );
    assert_eq!(
        shell.agent_variables(true).await,
        map(&[("AWS_REGION", "us-east-1")])
    );
}

#[tokio::test]
async fn a_ci_jobs_shell_isnt_read() {
    let shell = LoginShell::with_runner(
        ProcessRunner::default(),
        map(&[("SHELL", "/bin/sh"), ("CI", "true")]),
    );
    assert!(shell.agent_variables(false).await.is_empty());
}
