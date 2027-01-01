//! An environment's file, the env-var and file chains Engine uses for secrets and variables, and
//! that none of them shows a secret when printed.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crampet_primitives::error::Code;
use crampet_primitives::{Secret, SecretRedaction};
use crampet_projects::SecretProvider;
use crampet_projects::config::Environment;
use crampet_secrets::{
    EnvSecretProvider, EnvironmentFile, ProjectSecrets, ProjectVariables, Source,
};

const PASSWORD: &str = "correct horse battery staple";

/// `staging` in crampet.yaml: its variables and secrets.
fn staging() -> Environment {
    Environment::new(
        strings(&["TEST_USER_EMAIL", "API_HOST", "EMPTY"]),
        strings(&["TEST_USER_PASSWORD", "API_TOKEN", "PIN", "HASHED"]),
    )
    .unwrap()
}

// Environment

#[tokio::test]
async fn the_environment_holds_secrets_under_the_prefix() {
    // Given env vars with a secret, an empty one and an unrelated one
    let provider = EnvSecretProvider::new([
        ("SECRET_TEST_USER_PASSWORD", PASSWORD),
        ("SECRET_EMPTY", ""),
        ("HOME", "/Users/qa"),
    ]);

    // When / Then only the set, prefixed one is a secret
    assert_eq!(
        provider.secret("TEST_USER_PASSWORD").await.unwrap(),
        PASSWORD
    );
    assert_eq!(provider.names(), ["TEST_USER_PASSWORD"]);
    // A pipeline expands a secret it doesn't have to "": that's unset, not an empty password.
    let error = provider.secret("EMPTY").await.unwrap_err();
    assert_eq!(error.code, Code::SecretNotFound);
    assert_eq!(error.hint.as_deref(), Some("Set SECRET_EMPTY"));
    assert!(provider.secret("HOME").await.is_err());
}

#[test]
fn the_environment_keeps_only_secret_names() {
    // Given prefixed names, most of them not names
    let provider = EnvSecretProvider::new([
        ("SECRET_", "1"),
        ("SECRET_1PIN", "2"),
        ("SECRET_A-B", "3"),
        ("SECRET__OK", "4"),
    ]);

    // When / Then only the well-formed one is listed
    assert_eq!(provider.names(), ["_OK"]);
}

// File

#[tokio::test]
async fn the_file_is_read_as_dotenv() {
    // Given every dotenv form: comments, quotes, escapes, CR, `export`, a repeated name
    let file = file_with(&format!(
        "# Shared staging account
TEST_USER_EMAIL=qa@example.com # a comment
SECRET_TEST_USER_PASSWORD={}
export SECRET_API_TOKEN = 'single $quoted # not a comment'
SECRET_PIN=\"12\\\"34\\n\"\r
SECRET_HASHED=abc#def
EMPTY=
SECRET_PIN=5678

",
        PASSWORD.replace(' ', "-")
    ));
    let secrets = ProjectSecrets::reading(Some(file.clone()), no_env());

    // When / Then each value reads as written
    assert_eq!(
        file.variables().unwrap(),
        map(&[("TEST_USER_EMAIL", "qa@example.com")])
    );
    assert_eq!(
        secrets.secret("TEST_USER_PASSWORD").await.unwrap(),
        "correct-horse-battery-staple"
    );
    assert_eq!(
        secrets.secret("API_TOKEN").await.unwrap(),
        "single $quoted # not a comment"
    );
    assert_eq!(secrets.secret("PIN").await.unwrap(), "5678");
    assert_eq!(secrets.secret("HASHED").await.unwrap(), "abc#def");
    let names = file.names().unwrap();
    assert_eq!(names.variables, ["TEST_USER_EMAIL"]);
    assert_eq!(
        names.secrets,
        ["API_TOKEN", "HASHED", "PIN", "TEST_USER_PASSWORD"]
    );
}

#[tokio::test]
async fn a_missing_file_has_no_values() {
    // Given no file on disk
    let file = file_in(&temporary_directory());

    // When / Then there are no variables, and a secret's hint names the file
    assert!(file.variables().unwrap().is_empty());
    let error = ProjectSecrets::reading(Some(file.clone()), no_env())
        .secret("PIN")
        .await
        .unwrap_err();
    assert_eq!(error.code, Code::SecretNotFound);
    assert_eq!(
        error.hint,
        Some(format!(
            "Set SECRET_PIN, or add SECRET_PIN=… to {}",
            file.path.display()
        ))
    );
}

#[test]
fn a_bad_line_is_named_by_number_not_text() {
    let cases = [
        ("SECRET_PIN 1234", "staging.env:2: expected NAME=value"),
        (
            "1PIN=1234",
            "staging.env:2: a name is letters, digits and _, and doesn't start with a digit",
        ),
        (
            "SECRET_PIN=\"1234",
            "staging.env:2: a quoted value has no closing \"",
        ),
        (
            "SECRET_PIN='12'34",
            "staging.env:2: unexpected text after a quoted value",
        ),
        (
            "SECRET_CARD=1234",
            "staging.env:2: SECRET_CARD isn't one of `staging`'s secrets in crampet.yaml",
        ),
        (
            "PIN=1234",
            "staging.env:2: PIN isn't one of `staging`'s vars in crampet.yaml",
        ),
    ];
    for (line, message) in cases {
        // Given a file whose second line is bad
        let file = file_with(&format!("API_HOST=h\n{line}\n"));

        // When it's read
        let error = file.variables().unwrap_err();

        // Then the error names the line and never its value
        assert_eq!(error.code, Code::ConfigInvalid, "{line}");
        assert_eq!(error.message, format!(".crampet/env/{message}"), "{line}");
        assert!(!format!("{error:?}").contains("1234"), "{line}");
        assert!(!format!("{error}").contains("1234"), "{line}");
    }
}

#[test]
fn importing_merges_into_the_file_and_keeps_it_out_of_git() {
    // Given a file that sets a secret twice, and another file to import
    let directory = temporary_directory();
    let file = file_in(&directory);
    fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    fs::write(
        &file.path,
        "# Staging\nSECRET_PIN=1111\nAPI_HOST=h\nSECRET_PIN=2222\n",
    )
    .unwrap();
    let source = directory.parent().unwrap().join("ci.env");
    fs::write(
        &source,
        format!("SECRET_PIN=9999\nSECRET_TEST_USER_PASSWORD=\"{PASSWORD}\"\nTEST_USER_EMAIL=qa\n"),
    )
    .unwrap();

    // When it's imported
    let imported = file.import_values(&source).unwrap();

    // Then the first line of a name is replaced, later ones go, and the rest stays
    assert_eq!(
        imported,
        ["SECRET_PIN", "SECRET_TEST_USER_PASSWORD", "TEST_USER_EMAIL"]
    );
    assert_eq!(
        fs::read_to_string(&file.path).unwrap(),
        format!(
            "# Staging\nSECRET_PIN=9999\nAPI_HOST=h\nSECRET_TEST_USER_PASSWORD=\"{PASSWORD}\"\nTEST_USER_EMAIL=qa\n"
        )
    );
    // Only the owner reads it, and git ignores it
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&file.path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert_eq!(
        fs::read_to_string(directory.join(".gitignore")).unwrap(),
        "local/\nenv/*.env\n"
    );
}

#[tokio::test]
async fn importing_again_round_trips_quotes_and_lists_the_files_once() {
    // Given a file already imported into
    let directory = temporary_directory();
    let file = file_in(&directory);
    let source = directory.join("import.env");
    fs::write(&source, "SECRET_PIN=1\n").unwrap();
    file.import_values(&source).unwrap();
    fs::write(&source, r#"SECRET_API_TOKEN=" a \"b\" # c\\ ""#).unwrap();

    // When a value needing quotes is imported
    file.import_values(&source).unwrap();

    // Then it reads back, and `.gitignore` hasn't grown
    assert_eq!(
        ProjectSecrets::reading(Some(file), no_env())
            .secret("API_TOKEN")
            .await
            .unwrap(),
        r#" a "b" # c\ "#
    );
    assert_eq!(
        fs::read_to_string(directory.join(".gitignore")).unwrap(),
        "local/\nenv/*.env\n"
    );
}

#[test]
fn importing_adds_the_files_to_an_existing_gitignore() {
    // Given a `.gitignore` with no final newline
    let directory = temporary_directory();
    let gitignore = directory.join(".gitignore");
    fs::write(&gitignore, "local/").unwrap();
    let source = directory.join("import.env");
    fs::write(&source, "SECRET_PIN=1234\n").unwrap();

    // When a file is imported
    file_in(&directory).import_values(&source).unwrap();

    // Then the env files are on a line of their own
    assert_eq!(
        fs::read_to_string(&gitignore).unwrap(),
        "local/\nenv/*.env\n"
    );
}

#[test]
fn importing_a_missing_file_is_an_error() {
    // Given no file to import
    let directory = temporary_directory();
    let file = file_in(&directory);

    // When it's imported
    let error = file
        .import_values(&directory.join("missing.env"))
        .unwrap_err();

    // Then it's refused and nothing is written
    assert_eq!(error.code, Code::InvalidArguments);
    assert!(!file.path.exists());
}

#[test]
fn importing_an_undeclared_name_imports_nothing() {
    // Given an import with one name crampet.yaml doesn't declare
    let file = file_with("API_HOST=h\n");
    let source = file.path.parent().unwrap().join("ci.env");
    fs::write(&source, "SECRET_PIN=1\nGITHUB_TOKEN=abc\n").unwrap();

    // When it's imported
    let error = file.import_values(&source).unwrap_err();

    // Then the whole import is refused
    assert_eq!(error.code, Code::ConfigInvalid);
    assert_eq!(
        error.message,
        "ci.env:2: GITHUB_TOKEN isn't one of `staging`'s vars in crampet.yaml"
    );
    assert_eq!(fs::read_to_string(&file.path).unwrap(), "API_HOST=h\n");
}

#[test]
fn importing_skips_empty_values() {
    // Given a template with empty values
    let file = file_with("SECRET_PIN=1234\n");
    let source = file.path.parent().unwrap().join("template.env");
    fs::write(&source, "SECRET_PIN=\nSECRET_API_TOKEN=\nAPI_HOST=abc\n").unwrap();

    // When it's imported
    let imported = file.import_values(&source).unwrap();

    // Then only the set value comes in, and the existing secret stays
    assert_eq!(imported, ["API_HOST"]);
    assert_eq!(file.names().unwrap().secrets, ["PIN"]);
}

// Chains

#[tokio::test]
async fn the_environment_wins_over_the_file_for_secrets() {
    // Given secrets in the file and in env vars
    let file = file_with("SECRET_PIN=1111\nSECRET_TEST_USER_PASSWORD=from-file\n");
    let secrets = ProjectSecrets::reading(
        Some(file),
        [
            ("SECRET_TEST_USER_PASSWORD", PASSWORD),
            ("SECRET_GITHUB", "ghp"),
        ],
    );

    // When / Then each comes from the environment first, with its sources listed
    assert_eq!(
        secrets.secret("TEST_USER_PASSWORD").await.unwrap(),
        PASSWORD
    );
    assert_eq!(secrets.secret("PIN").await.unwrap(), "1111");
    // The prefix is the allow-list: any `SECRET_<NAME>` is a secret, declared or not.
    assert_eq!(secrets.secret("GITHUB").await.unwrap(), "ghp");
    assert_eq!(
        secrets.sources().unwrap(),
        BTreeMap::from([
            ("API_TOKEN".to_owned(), vec![]),
            ("HASHED".to_owned(), vec![]),
            ("PIN".to_owned(), vec![Source::File]),
            ("GITHUB".to_owned(), vec![Source::Environment]),
            (
                "TEST_USER_PASSWORD".to_owned(),
                vec![Source::Environment, Source::File]
            ),
        ])
    );
    // Each one's value from its first source; a declared secret nothing sets has none.
    assert_eq!(
        secrets.values().unwrap(),
        BTreeMap::from([
            ("PIN".to_owned(), Secret::new("1111".to_owned())),
            ("GITHUB".to_owned(), Secret::new("ghp".to_owned())),
            (
                "TEST_USER_PASSWORD".to_owned(),
                Secret::new(PASSWORD.to_owned())
            ),
        ])
    );
}

#[tokio::test]
async fn without_an_environment_secrets_come_from_env_vars_only() {
    // Given no environment selected
    let secrets = ProjectSecrets::reading(None, [("SECRET_PIN", "1234")]);

    // When / Then env vars are read, and a miss suggests `--env`
    assert_eq!(secrets.secret("PIN").await.unwrap(), "1234");
    let error = secrets.secret("NOPE").await.unwrap_err();
    assert_eq!(
        error.hint.as_deref(),
        Some("Set SECRET_NOPE, or select an environment whose file has it with --env")
    );
}

#[test]
fn variables_are_read_only_when_declared_and_the_environment_wins() {
    // Given variables in the file and in env vars, some undeclared
    let file = file_with("TEST_USER_EMAIL=file@example.com\nAPI_HOST=staging.example.com\n");
    let variables = ProjectVariables::new(
        file,
        [
            ("TEST_USER_EMAIL", "ci@example.com"),
            ("EMPTY", ""),
            ("GITHUB_TOKEN", "ghp"),
            ("HOME", "/"),
        ],
    );

    // When / Then only declared ones are read, the environment first
    assert_eq!(
        variables.values().unwrap(),
        map(&[
            ("TEST_USER_EMAIL", "ci@example.com"),
            ("API_HOST", "staging.example.com"),
        ])
    );
    assert_eq!(
        variables.sources().unwrap(),
        BTreeMap::from([
            (
                "TEST_USER_EMAIL".to_owned(),
                vec![Source::Environment, Source::File]
            ),
            ("API_HOST".to_owned(), vec![Source::File]),
            ("EMPTY".to_owned(), vec![]),
        ])
    );
}

// Printing

/// Boundary 7: once resolved, a secret shows in no `Debug` or `Display` of
/// the crate's types, of what they return, or of the errors they give.
#[tokio::test]
async fn no_debug_or_display_output_shows_a_resolved_secret() {
    // Given secrets resolved every way the crate resolves one, and the errors it gives
    let file = file_with(&format!(
        "SECRET_PIN=\"{PASSWORD}\"\nSECRET_API_TOKEN={}\nAPI_HOST=h\n",
        PASSWORD.replace(' ', "_")
    ));
    let secrets = ProjectSecrets::reading(
        Some(file.clone()),
        [("SECRET_TEST_USER_PASSWORD", PASSWORD)],
    );
    let variables = ProjectVariables::new(file.clone(), [("TEST_USER_EMAIL", "qa@example.com")]);
    assert_eq!(secrets.secret("PIN").await.unwrap(), PASSWORD);
    assert_eq!(
        secrets.secret("TEST_USER_PASSWORD").await.unwrap(),
        PASSWORD
    );
    let values = secrets.values().unwrap();
    assert_eq!(values["PIN"].expose(), PASSWORD);
    let missing = secrets.secret("HASHED").await.unwrap_err();
    let bad = file_with(&format!("SECRET_PIN=\"{PASSWORD}\n"))
        .variables()
        .unwrap_err();
    let undeclared = file_with(&format!("SECRET_CARD={PASSWORD}\n"))
        .names()
        .unwrap_err();

    // When all of it is printed
    let printed = [
        format!("{secrets:?}"),
        format!("{secrets:#?}"),
        format!("{secrets}"),
        format!("{}", secrets.environment),
        format!("{:?}", secrets.environment),
        format!("{:#?}", secrets.environment),
        format!("{file}"),
        format!("{file:?}"),
        format!("{file:#?}"),
        format!("{variables:?}"),
        format!("{variables:#?}"),
        format!("{values:?}"),
        format!("{values:#?}"),
        format!("{:?}", secrets.sources().unwrap()),
        format!("{:?}", file.names().unwrap()),
        format!("{missing:?}"),
        format!("{missing}"),
        format!("{bad:?}"),
        format!("{bad}"),
        format!("{undeclared:?}"),
        format!("{undeclared}"),
    ];

    // Then no value shows
    for text in &printed {
        assert!(!text.contains(PASSWORD), "{text}");
        assert!(!text.contains(&PASSWORD.replace(' ', "_")), "{text}");
    }
    assert_eq!(
        format!("{}", secrets.environment),
        r#"EnvSecretProvider(names: ["TEST_USER_PASSWORD"])"#
    );
    // The values are what a session's log redacts
    let redaction = SecretRedaction::new(
        values
            .iter()
            .map(|(name, value)| (name.as_str(), value.expose().as_str())),
    );
    assert!(
        !redaction
            .redacting(&format!("typed {PASSWORD}"))
            .contains(PASSWORD)
    );
}

/// A file saved with CRLF endings (Windows).
#[test]
fn a_crlf_file_reads_like_an_lf_one() {
    // Given the same file with each line ending
    let text = "# Staging\nTEST_USER_EMAIL=qa@example.com\nSECRET_PIN=\"12 34\"\nAPI_HOST=h # c\n";
    let lf = file_with(text);
    let crlf = file_with(&text.replace('\n', "\r\n"));

    // When / Then both read the same
    assert_eq!(crlf.variables().unwrap(), lf.variables().unwrap());
    assert_eq!(crlf.names().unwrap(), lf.names().unwrap());
    assert_eq!(
        ProjectSecrets::reading(Some(crlf), no_env())
            .values()
            .unwrap(),
        ProjectSecrets::reading(Some(lf), no_env())
            .values()
            .unwrap()
    );
}

// Helpers

fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn map(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

fn no_env() -> [(&'static str, &'static str); 0] {
    []
}

/// A new, empty folder standing in for a project's `.crampet`.
fn temporary_directory() -> PathBuf {
    let directory = std::env::temp_dir()
        .join(format!("crampet-secrets-{}", uuid::Uuid::new_v4()))
        .join(".crampet");
    fs::create_dir_all(&directory).unwrap();
    directory
}

/// `staging`'s file in `directory`.
fn file_in(directory: &Path) -> EnvironmentFile {
    EnvironmentFile::new(directory, "staging", staging())
}

/// `staging`'s `env/staging.env` with `text`, in a new folder.
fn file_with(text: &str) -> EnvironmentFile {
    let file = file_in(&temporary_directory());
    fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    fs::write(&file.path, text).unwrap();
    file
}

/// D78: the OS's own rule for env var names.
#[cfg(windows)]
#[tokio::test]
async fn windows_matches_env_vars_ignoring_case() {
    // Given env vars in mixed case
    let secrets = ProjectSecrets::reading(None, [("Secret_Pin", "1234")]);
    let variables = ProjectVariables::new(file_with(""), [("Api_Host", "staging.example.com")]);

    // When / Then any case finds them
    assert_eq!(secrets.secret("PIN").await.unwrap(), "1234");
    assert_eq!(secrets.secret("pin").await.unwrap(), "1234");
    assert_eq!(
        variables.values().unwrap()["API_HOST"],
        "staging.example.com"
    );
}

/// D78: the OS's own rule for env var names.
#[cfg(not(windows))]
#[tokio::test]
async fn env_vars_match_exactly_off_windows() {
    // Given env vars in mixed case
    let secrets = ProjectSecrets::reading(None, [("Secret_Pin", "1234"), ("SECRET_Pin", "5678")]);
    let variables = ProjectVariables::new(file_with(""), [("Api_Host", "staging.example.com")]);

    // When / Then only the exact prefix and name are found
    assert_eq!(secrets.secret("Pin").await.unwrap(), "5678");
    assert!(secrets.secret("PIN").await.is_err());
    assert!(variables.values().unwrap().is_empty());
}
