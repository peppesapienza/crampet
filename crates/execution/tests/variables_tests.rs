//! Ported from `VariablesTests`: a run's `${vars.…}` are checked before it starts, through the
//! flows it calls.

use std::collections::{BTreeMap, HashMap};

use crampet_execution::Variables;
use crampet_flows::FlowLibrary;
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Platform};

/// `pay.card` launches with `${vars.API_HOST}`, then calls `auth.login`, passing it `NAME`;
/// `auth.login` types `${vars.EMAIL}` and asserts a greeting with `${vars.NAME}`.
fn library() -> FlowLibrary {
    let files: BTreeMap<String, String> = [
        (
            "auth/login.flow.yaml",
            r#"crampet: 0
id: auth.login
name: Log in
intent: Log in
steps:
  - id: s1
    intent: Type the email
    inputText: { selector: { id: signIn.email }, text: "${vars.EMAIL}" }
  - id: s2
    intent: The greeting names the user
    assertVisible: { selector: { label: "Hi ${vars.NAME}" } }"#,
        ),
        (
            "pay/card.flow.yaml",
            r#"crampet: 0
id: pay.card
name: Card
intent: Log in and see the card
preconditions:
  launchApp: { arguments: ["-host", "${vars.API_HOST}"] }
steps:
  - id: s1
    intent: Log in
    runFlow: { ref: auth.login, vars: { NAME: "${vars.USER_NAME}" } }
  - id: s2
    intent: The card is shown
    assertVisible: { selector: { id: "card.${platform}" } }"#,
        ),
    ]
    .into_iter()
    .map(|(path, text)| (path.to_owned(), text.to_owned()))
    .collect();
    FlowLibrary::from_files(&files).unwrap()
}

fn variables(values: &[(&str, &str)]) -> Variables {
    Variables::new(
        values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect::<HashMap<_, _>>(),
        "run-1",
        "20261012T120000",
        Platform::Ios,
        |name| async move {
            Err(CrampetError::new(
                Code::SecretNotFound,
                format!("No secret {name}"),
            ))
        },
    )
}

#[test]
fn passes_when_every_variable_has_a_value() {
    let library = library();
    let pay = library.flow(&FlowId::new("pay.card")).unwrap().clone();
    variables(&[("API_HOST", "h"), ("USER_NAME", "Ada"), ("EMAIL", "e")])
        .check(&[pay], &library)
        .unwrap();
    // Run on its own, `auth.login` takes NAME from the environment.
    let login = library.flow(&FlowId::new("auth.login")).unwrap().clone();
    variables(&[("EMAIL", "e"), ("NAME", "Ada")])
        .check(&[login], &library)
        .unwrap();
}

#[test]
fn names_each_missing_variable_and_where_its_used() {
    let library = library();
    let pay = library.flow(&FlowId::new("pay.card")).unwrap().clone();

    let error = variables(&[("USER_NAME", "Ada")])
        .check(&[pay], &library)
        .unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(
        error.message,
        "No values for ${vars.API_HOST} (`pay.card` preconditions), \
         ${vars.EMAIL} (`auth.login` step s1)"
    );
    assert!(error.hint.unwrap().contains(".crampet/env/<name>.env"));
    // `pay.card` passes NAME to `auth.login`, so only a direct run of `auth.login` needs it.
    let login = library.flow(&FlowId::new("auth.login")).unwrap().clone();
    let error = variables(&[("EMAIL", "e")])
        .check(&[login], &library)
        .unwrap_err();
    assert_eq!(
        error.message,
        "No value for ${vars.NAME} (`auth.login` step s2)"
    );
}
