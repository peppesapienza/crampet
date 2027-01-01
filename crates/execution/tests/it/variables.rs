//! A run's `${vars.…}` are checked before it starts, through the
//! flows it calls.

use std::collections::{BTreeMap, HashMap};

use crampet_execution::Variables;
use crampet_flows::{Flow, FlowLibrary};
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

fn flow(library: &FlowLibrary, id: &str) -> Flow {
    library.flow(&FlowId::new(id)).unwrap().clone()
}

#[test]
fn the_check_passes_when_every_variable_has_a_value() {
    let library = library();
    for (id, values) in [
        (
            "pay.card",
            &[("API_HOST", "h"), ("USER_NAME", "Ada"), ("EMAIL", "e")][..],
        ),
        // Run on its own, `auth.login` takes NAME from the environment.
        ("auth.login", &[("EMAIL", "e"), ("NAME", "Ada")]),
    ] {
        // Given values for all the flow uses
        let variables = variables(values);

        // When / Then the check passes
        variables
            .check(&[flow(&library, id)], &library)
            .unwrap_or_else(|error| panic!("{id}: {error}"));
    }
}

#[test]
fn each_missing_variable_is_named_with_where_its_used() {
    let library = library();
    for (id, values, message) in [
        (
            "pay.card",
            ("USER_NAME", "Ada"),
            "No values for ${vars.API_HOST} (`pay.card` preconditions), \
             ${vars.EMAIL} (`auth.login` step s1)",
        ),
        // `pay.card` passes NAME to `auth.login`, so only a direct run needs it.
        (
            "auth.login",
            ("EMAIL", "e"),
            "No value for ${vars.NAME} (`auth.login` step s2)",
        ),
    ] {
        // Given values for only some
        let variables = variables(&[values]);

        // When checking
        let error = variables
            .check(&[flow(&library, id)], &library)
            .unwrap_err();

        // Then the missing ones are named
        assert_eq!(
            (error.code, error.message.as_str()),
            (Code::InvalidArguments, message),
            "{id}"
        );
        assert!(error.hint.unwrap().contains(".crampet/env/<name>.env"));
    }
}
