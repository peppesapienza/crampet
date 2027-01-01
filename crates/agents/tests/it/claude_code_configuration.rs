//! `Configuration`: which `claude` runs, as whom, and with what environment.

use std::collections::BTreeMap;
use std::path::Path;

use crampet_agents::claude_code::{
    Authentication, CloudProvider, Configuration, is_agent_variable,
};
use crampet_primitives::error::Code;

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|&(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

fn authentication(environment: &[(&str, &str)], stored_key: Option<&str>) -> Authentication {
    Authentication::from_environment(&map(environment), stored_key)
}

#[test]
fn the_login_command_quotes_apostrophes() {
    // Given paths with an apostrophe
    let configuration = Configuration {
        config_directory: Some("/Users/o'brien/claude".into()),
        ..Configuration::new(
            "/Users/o'brien/.local/bin/claude",
            Authentication::ClaudeLogin,
        )
    };

    // When the sign-in command is written
    let command = configuration.login_command();

    // Then each is quoted for a shell
    assert_eq!(
        command,
        r"CLAUDE_CONFIG_DIR='/Users/o'\''brien/claude' '/Users/o'\''brien/.local/bin/claude' auth login"
    );
}

#[test]
fn claude_gets_the_basics_then_the_variables_then_the_authentication() {
    // Given a parent session's environment, and variables that also set the key
    let configuration = Configuration {
        config_directory: Some("/tmp/claude-config".into()),
        variables: map(&[
            ("ANTHROPIC_BASE_URL", "https://gw"),
            ("ANTHROPIC_API_KEY", "sk-variable"),
        ]),
        ..Configuration::new(
            "/usr/local/bin/claude",
            Authentication::ApiKey("sk-key".into()),
        )
    };
    let inherited = map(&[
        ("PATH", "/usr/bin"),
        ("HOME", "/Users/me"),
        ("LANG", "en_AU.UTF-8"),
        ("ANTHROPIC_BASE_URL", "http://127.0.0.1:1234"),
        ("CLAUDECODE", "1"),
        ("CLAUDE_CODE_SESSION_ID", "parent"),
        ("ANTHROPIC_API_KEY", "sk-parent"),
        ("SECRET_PIN", "1234"),
    ]);

    // When claude's environment is built
    let environment = configuration.environment(&inherited);

    // Then only the basics are inherited, and the authentication wins
    assert_eq!(
        environment,
        map(&[
            ("PATH", "/usr/bin"),
            ("HOME", "/Users/me"),
            ("LANG", "en_AU.UTF-8"),
            ("ANTHROPIC_BASE_URL", "https://gw"),
            ("ANTHROPIC_API_KEY", "sk-key"),
            ("CLAUDE_CONFIG_DIR", "/tmp/claude-config"),
        ])
    );
}

#[test]
fn the_environments_key_comes_before_the_keychains_and_the_login() {
    let key = |key: &str| Authentication::ApiKey(key.into());
    let login = Authentication::ClaudeLogin;
    for (name, environment, stored, expected) in [
        ("both", Some("sk-env"), Some("sk-kc"), key("sk-env")),
        ("environment only", Some("sk-env"), None, key("sk-env")),
        ("stored only", None, Some("sk-kc"), key("sk-kc")),
        ("empty variable", Some(""), Some("sk-kc"), key("sk-kc")),
        (
            "empty variable, nothing stored",
            Some(""),
            None,
            login.clone(),
        ),
        ("empty stored key", None, Some(""), login.clone()),
        ("neither", None, None, login),
    ] {
        // Given a key in the environment, the Keychain, both or neither
        let environment: Vec<_> = environment
            .map(|key| ("ANTHROPIC_API_KEY", key))
            .into_iter()
            .collect();

        // When / Then the authentication is picked
        assert_eq!(authentication(&environment, stored), expected, "{name}");
    }
}

#[test]
fn a_cloud_provider_comes_before_any_key() {
    // Given Bedrock variables and an API key
    let environment = [
        ("CLAUDE_CODE_USE_BEDROCK", "1"),
        ("AWS_REGION", "eu-west-1"),
        ("ANTHROPIC_API_KEY", "sk"),
        ("OTHER", "x"),
    ];

    // When the authentication is picked
    let picked = authentication(&environment, None);

    // Then it's the provider, with the agent variables
    assert_eq!(picked.cloud_provider(), Some(CloudProvider::Bedrock));
    assert_eq!(
        picked,
        Authentication::CloudProvider(map(&environment[..3]))
    );
}

#[test]
fn a_cloud_provider_is_on_only_when_its_switch_is() {
    for (variable, value, expected) in [
        (
            "CLAUDE_CODE_USE_VERTEX",
            "true",
            Some(CloudProvider::Vertex),
        ),
        ("CLAUDE_CODE_USE_BEDROCK", "0", None),
    ] {
        // Given a provider's switch
        let environment = [(variable, value)];

        // When the authentication is picked
        let picked = authentication(&environment, None);

        // Then only a switched-on one counts
        assert_eq!(picked.cloud_provider(), expected, "{variable}={value}");
    }
}

#[test]
fn only_agent_variables_are_taken_from_elsewhere() {
    for (name, expected) in [
        ("ANTHROPIC_API_KEY", true),
        ("AWS_SECRET_ACCESS_KEY", true),
        ("CLOUD_ML_REGION", true),
        // A parent session's.
        ("ANTHROPIC_BASE_URL", false),
        ("GITHUB_TOKEN", false),
    ] {
        // When / Then the name is judged
        assert_eq!(is_agent_variable(name), expected, "{name}");
    }
}

#[cfg(unix)]
#[test]
fn the_settings_path_is_used_instead_of_path() {
    // Given a `PATH` without claude, and a settings path
    let environment = map(&[("PATH", "/nowhere")]);

    // When claude is discovered
    let configuration = Configuration::discover(
        &environment,
        Some(Path::new("/usr/bin/true")),
        None,
        BTreeMap::new(),
        Some("sk-kc"),
    )
    .unwrap();

    // Then the settings path runs, with the stored key
    assert_eq!(configuration.executable, Path::new("/usr/bin/true"));
    assert_eq!(
        configuration.authentication,
        Authentication::ApiKey("sk-kc".into())
    );
}

#[test]
fn a_settings_path_that_isnt_a_program_is_unavailable_even_when_path_has_claude() {
    // Given a settings path that leads nowhere
    let settings = Path::new("/nowhere/claude");

    // When claude is discovered
    let error = Configuration::discover(
        &map(&[("PATH", "/usr/bin")]),
        Some(settings),
        None,
        BTreeMap::new(),
        None,
    )
    .unwrap_err();

    // Then it's refused rather than falling back
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert_eq!(error.message, "/nowhere/claude isn't a program");
}
