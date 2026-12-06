//! `ClaudeCodeConfigurationTests`.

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

fn login(executable: &str, config_directory: Option<&str>) -> Configuration {
    Configuration {
        config_directory: config_directory.map(Into::into),
        ..Configuration::new(executable, Authentication::ClaudeLogin)
    }
}

#[test]
fn login_command_sets_the_config_directory() {
    assert_eq!(
        login("/usr/local/bin/claude", Some("/tmp/claude-config")).login_command(),
        "CLAUDE_CONFIG_DIR='/tmp/claude-config' '/usr/local/bin/claude' auth login"
    );
}

#[test]
fn without_a_config_directory_claude_uses_its_own_setup() {
    let configuration = login("/usr/local/bin/claude", None);
    assert_eq!(
        configuration.environment(&map(&[("PATH", "/usr/bin")])),
        map(&[("PATH", "/usr/bin")])
    );
    assert_eq!(
        configuration.login_command(),
        "'/usr/local/bin/claude' auth login"
    );
}

#[test]
fn login_command_quotes_apostrophes() {
    assert_eq!(
        login(
            "/Users/o'brien/.local/bin/claude",
            Some("/Users/o'brien/claude")
        )
        .login_command(),
        r"CLAUDE_CONFIG_DIR='/Users/o'\''brien/claude' '/Users/o'\''brien/.local/bin/claude' auth login"
    );
}

#[test]
fn environment_keeps_only_the_basics_and_adds_credentials() {
    let configuration = Configuration {
        config_directory: Some("/tmp/claude-config".into()),
        ..Configuration::new(
            "/usr/local/bin/claude",
            Authentication::ApiKey("sk-test".into()),
        )
    };
    let environment = configuration.environment(&map(&[
        ("PATH", "/usr/bin"),
        ("HOME", "/Users/me"),
        ("LANG", "en_AU.UTF-8"),
        ("ANTHROPIC_BASE_URL", "http://127.0.0.1:1234"),
        ("CLAUDECODE", "1"),
        ("CLAUDE_CODE_SESSION_ID", "parent"),
        ("ANTHROPIC_API_KEY", "sk-parent"),
    ]));
    assert_eq!(
        environment,
        map(&[
            ("PATH", "/usr/bin"),
            ("HOME", "/Users/me"),
            ("LANG", "en_AU.UTF-8"),
            ("ANTHROPIC_API_KEY", "sk-test"),
            ("CLAUDE_CONFIG_DIR", "/tmp/claude-config"),
        ])
    );
}

fn authentication(environment: &[(&str, &str)], stored_key: Option<&str>) -> Authentication {
    Authentication::from_environment(&map(environment), stored_key)
}

#[test]
fn the_environments_key_comes_before_the_keychains_and_the_login() {
    let key = |key: &str| Authentication::ApiKey(key.into());
    assert_eq!(
        authentication(&[("ANTHROPIC_API_KEY", "sk-env")], Some("sk-kc")),
        key("sk-env")
    );
    assert_eq!(authentication(&[], Some("sk-kc")), key("sk-kc"));
    assert_eq!(
        authentication(&[("ANTHROPIC_API_KEY", "")], Some("sk-kc")),
        key("sk-kc")
    );
    assert_eq!(authentication(&[], Some("")), Authentication::ClaudeLogin);
    assert_eq!(authentication(&[], None), Authentication::ClaudeLogin);
}

#[test]
fn a_cloud_provider_comes_before_any_key() {
    let bedrock = [
        ("CLAUDE_CODE_USE_BEDROCK", "1"),
        ("AWS_REGION", "eu-west-1"),
        ("OTHER", "x"),
    ];
    let mut with_key = bedrock.to_vec();
    with_key.push(("ANTHROPIC_API_KEY", "sk"));
    assert_eq!(
        authentication(&with_key, None),
        Authentication::CloudProvider(map(&[
            ("CLAUDE_CODE_USE_BEDROCK", "1"),
            ("AWS_REGION", "eu-west-1"),
            ("ANTHROPIC_API_KEY", "sk"),
        ]))
    );
    assert_eq!(
        authentication(&bedrock, None).cloud_provider(),
        Some(CloudProvider::Bedrock)
    );
    assert_eq!(
        authentication(&[("CLAUDE_CODE_USE_VERTEX", "true")], None).cloud_provider(),
        Some(CloudProvider::Vertex)
    );
    assert_eq!(
        authentication(&[("CLAUDE_CODE_USE_BEDROCK", "0")], None),
        Authentication::ClaudeLogin
    );
}

#[test]
fn only_agent_variables_are_taken_from_elsewhere() {
    assert!(is_agent_variable("ANTHROPIC_API_KEY"));
    assert!(is_agent_variable("AWS_SECRET_ACCESS_KEY"));
    assert!(is_agent_variable("CLOUD_ML_REGION"));
    assert!(
        !is_agent_variable("ANTHROPIC_BASE_URL"),
        "a parent session's"
    );
    assert!(!is_agent_variable("GITHUB_TOKEN"));
}

#[test]
fn variables_are_added_and_the_authentications_come_last() {
    let configuration = Configuration {
        variables: map(&[
            ("ANTHROPIC_BASE_URL", "https://gw"),
            ("ANTHROPIC_API_KEY", "sk-variable"),
        ]),
        ..Configuration::new(
            "/usr/local/bin/claude",
            Authentication::ApiKey("sk-key".into()),
        )
    };
    assert_eq!(
        configuration.environment(&map(&[("PATH", "/usr/bin"), ("SECRET", "x")])),
        map(&[
            ("PATH", "/usr/bin"),
            ("ANTHROPIC_BASE_URL", "https://gw"),
            ("ANTHROPIC_API_KEY", "sk-key"),
        ])
    );
}

#[test]
fn printing_the_configuration_shows_no_variable_values() {
    let configuration = Configuration {
        variables: map(&[("AWS_SECRET_ACCESS_KEY", "aws-secret")]),
        ..Configuration::new(
            "/usr/local/bin/claude",
            Authentication::ApiKey("sk-key".into()),
        )
    };
    for text in [
        configuration.to_string(),
        format!("{configuration:?}"),
        format!("{configuration:#?}"),
    ] {
        assert!(text.contains("AWS_SECRET_ACCESS_KEY"));
        assert!(
            !text.contains("aws-secret") && !text.contains("sk-key"),
            "{text}"
        );
    }
    assert_eq!(
        configuration.to_string(),
        r#"Configuration(executable: /usr/local/bin/claude, configDirectory: nil, authentication: .apiKey(<redacted>), variables: ["AWS_SECRET_ACCESS_KEY"])"#
    );
}

#[cfg(unix)]
#[test]
fn the_settings_path_is_used_instead_of_path() {
    let configuration = Configuration::discover(
        &map(&[("PATH", "/nowhere")]),
        Some(Path::new("/usr/bin/true")),
        None,
        BTreeMap::new(),
        Some("sk-kc"),
    )
    .unwrap();
    assert_eq!(configuration.executable, Path::new("/usr/bin/true"));
    assert_eq!(
        configuration.authentication,
        Authentication::ApiKey("sk-kc".into())
    );
}

#[test]
fn a_settings_path_that_isnt_a_program_is_unavailable_even_when_path_has_claude() {
    let error = Configuration::discover(
        &map(&[("PATH", "/usr/bin")]),
        Some(Path::new("/nowhere/claude")),
        None,
        BTreeMap::new(),
        None,
    )
    .unwrap_err();
    assert_eq!(error.code, Code::AgentBackendUnavailable);
    assert_eq!(error.message, "/nowhere/claude isn't a program");
}
