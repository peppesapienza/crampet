//! `AuthCommandTests.swift`.

use crampet_cli::commands::AuthCommand;

#[test]
fn an_assignment_splits_at_its_first_equals() {
    let (name, value) = AuthCommand::assignment("ANTHROPIC_BASE_URL=https://gw?a=b").unwrap();
    assert_eq!(name, "ANTHROPIC_BASE_URL");
    assert_eq!(value.as_deref(), Some("https://gw?a=b"));
}

#[test]
fn a_name_alone_has_no_value_and_an_empty_one_is_empty() {
    assert_eq!(
        AuthCommand::assignment("AWS_SECRET_ACCESS_KEY").unwrap().1,
        None
    );
    assert_eq!(
        AuthCommand::assignment("AWS_REGION=").unwrap().1.as_deref(),
        Some("")
    );
}

#[test]
fn an_assignment_without_a_name_is_refused() {
    for assignment in ["", "=value"] {
        assert!(AuthCommand::assignment(assignment).is_err(), "{assignment}");
    }
}
