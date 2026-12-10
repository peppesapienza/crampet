//! `EngineProjectTests.signIn` and `.settings`: a flow, and one that calls it.

pub const SIGN_IN: &str = r#"crampet: 0
id: auth.sign-in
name: Sign in
intent: Sign in and land on Home
tags: [auth, smoke]
steps:
  - id: s1
    intent: Open the sign-in screen
    tapOn:
      selector: { id: "welcome.signIn" }
"#;

pub const SETTINGS: &str = "crampet: 0
id: account.settings
name: Open settings
intent: Open the settings from Home
env: [staging]
steps:
  - id: s1
    intent: Sign in
    runFlow:
      ref: auth.sign-in
";

/// Flow files by their path under `.crampet/flows`.
pub fn files(files: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect()
}
