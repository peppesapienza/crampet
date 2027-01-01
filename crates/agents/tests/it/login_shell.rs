//! Reading the login shell's agent variables (ADR-0017).

use crate::support;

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
    let marked = format!(
        "Welcome! AWS_REGION=printed-by-the-profile\n{}AWS_REGION=eu-west-1\0\
         ANTHROPIC_API_KEY=sk=with=equals\0GITHUB_TOKEN=x\0PATH=/bin\0",
        LoginShell::MARKER
    );
    for (name, output, expected) in [
        (
            "after the marker",
            marked.as_str(),
            map(&[
                ("AWS_REGION", "eu-west-1"),
                ("ANTHROPIC_API_KEY", "sk=with=equals"),
            ]),
        ),
        ("no marker", "ANTHROPIC_API_KEY=sk\0", map(&[])),
    ] {
        // When the shell's output is read
        let variables = LoginShell::agent_variables_in(output);

        // Then only the agent variables the marker introduces are kept
        assert_eq!(variables, expected, "{name}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_real_shell_is_read_once_until_refreshed() {
    // Given a shell whose profile exports a variable, already read once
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
    let first = shell.agent_variables(false).await;
    std::fs::write(&profile, "export AWS_REGION=us-east-1\n").unwrap();

    // When it's read again, then refreshed
    let cached = shell.agent_variables(false).await;
    let refreshed = shell.agent_variables(true).await;

    // Then only the refresh sees the change
    assert_eq!(first, map(&[("AWS_REGION", "eu-west-1")]));
    assert_eq!(cached, first);
    assert_eq!(refreshed, map(&[("AWS_REGION", "us-east-1")]));
}

#[tokio::test]
async fn a_ci_jobs_shell_isnt_read() {
    // Given a CI job's environment
    let shell = LoginShell::with_runner(
        ProcessRunner::default(),
        map(&[("SHELL", "/bin/sh"), ("CI", "true")]),
    );

    // When its variables are asked for
    let variables = shell.agent_variables(false).await;

    // Then there are none
    assert!(variables.is_empty());
}
