//! Secret redaction, and `Secret<T>`.

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, RedactingSecrets, Secret, SecretRedaction};

#[test]
fn a_value_is_shown_by_name() {
    assert_eq!(
        "typed hunter2 into the field".redacting_secrets([("PASSWORD", "hunter2")]),
        "typed ${secrets.PASSWORD} into the field"
    );
}

#[test]
fn every_occurrence_is_replaced() {
    assert_eq!(
        "1234, 1234 and 1234".redacting_secrets([("PIN", "1234")]),
        "${secrets.PIN}, ${secrets.PIN} and ${secrets.PIN}"
    );
    assert_eq!(
        "12341234".redacting_secrets([("PIN", "1234")]),
        "${secrets.PIN}${secrets.PIN}"
    );
}

#[test]
fn a_secret_containing_another_is_replaced_whole() {
    let secrets = [
        ("PIN", "1234"),
        ("LONG_PIN", "12345"),
        ("TOKEN", "abc"),
        ("LONG_TOKEN", "xabcx"),
    ];
    assert_eq!(
        "pin 1234 then 12345".redacting_secrets(secrets),
        "pin ${secrets.PIN} then ${secrets.LONG_PIN}"
    );
    assert_eq!(
        "xabcx abc".redacting_secrets(secrets),
        "${secrets.LONG_TOKEN} ${secrets.TOKEN}"
    );
}

#[test]
fn overlapping_values_take_the_earlier_one_and_leave_the_rest() {
    // "abcd" and "cdef" overlap in "abcdef": the one that starts first wins, "ef" stays.
    assert_eq!(
        "abcdef".redacting_secrets([("A", "abcd"), ("B", "cdef")]),
        "${secrets.A}ef"
    );
}

#[test]
fn equal_length_values_are_decided_by_name() {
    // Two secrets with the same value show the same name, whatever the input's order.
    assert_eq!(
        "same".redacting_secrets([("B", "same"), ("A", "same")]),
        "${secrets.A}"
    );
    assert_eq!(
        "same".redacting_secrets([("A", "same"), ("B", "same")]),
        "${secrets.A}"
    );
}

#[test]
fn a_replacement_is_never_rescanned() {
    // The first secret's placeholder contains the second's value.
    assert_eq!(
        "one".redacting_secrets([("ONE", "one"), ("OTHER", "ONE")]),
        "${secrets.ONE}"
    );
    assert_eq!(
        "one ONE".redacting_secrets([("ONE", "one"), ("OTHER", "ONE")]),
        "${secrets.ONE} ${secrets.OTHER}"
    );
}

#[test]
fn empty_values_are_skipped() {
    assert_eq!("unchanged".redacting_secrets([("EMPTY", "")]), "unchanged");
    assert_eq!(
        "a1b".redacting_secrets([("EMPTY", ""), ("ONE", "1")]),
        "a${secrets.ONE}b"
    );
    assert!(SecretRedaction::new([("EMPTY", "")]).is_empty());
}

#[test]
fn nothing_to_redact_returns_the_string() {
    assert_eq!(
        "hello".redacting_secrets(Vec::<(String, String)>::new()),
        "hello"
    );
    assert_eq!("".redacting_secrets([("A", "x")]), "");
    assert_eq!(SecretRedaction::none().redacting("hello"), "hello");
    assert!(!SecretRedaction::new([("A", "x")]).is_empty());
}

#[test]
fn matching_is_exact_and_case_sensitive() {
    assert_eq!(
        "Hunter2 hunter2".redacting_secrets([("P", "hunter2")]),
        "Hunter2 ${secrets.P}"
    );
}

#[test]
fn a_truncated_value_is_shown_by_name_too() {
    let redaction = SecretRedaction::new([("LONG", "0123456789abcdefghij"), ("SHORT", "0123")])
        .matching_truncations(18, "...");
    assert_eq!(
        redaction.redacting("Type '0123456789abcdefgh...' into field"),
        "Type '${secrets.LONG}...' into field"
    );
    // The whole value still wins, and a value no longer than the cut isn't matched twice.
    assert_eq!(
        redaction.redacting("0123456789abcdefghij"),
        "${secrets.LONG}"
    );
    assert_eq!(redaction.redacting("0123..."), "${secrets.SHORT}...");
}

#[test]
fn a_redaction_shows_placeholders_never_values() {
    let redaction = SecretRedaction::new([("B", "hunter2"), ("A", "1234")]);
    assert_eq!(
        format!("{redaction:?}"),
        "SecretRedaction(${secrets.A}, ${secrets.B})"
    );
}

#[test]
fn an_error_is_redacted_in_message_and_hint() {
    let redaction = SecretRedaction::new([("PIN", "1234")]);
    let error = CrampetError::new(Code::TargetNotFound, "typed 1234").with_hint("not 1234");
    assert_eq!(
        error.redacting(&redaction),
        CrampetError::new(Code::TargetNotFound, "typed ${secrets.PIN}")
            .with_hint("not ${secrets.PIN}")
    );
}

#[test]
fn a_secret_never_prints_its_value() {
    let token = Secret::new(String::from("sk-live-1234"));
    assert_eq!(format!("{token:?}"), "Secret(<redacted>)");
    assert_eq!(
        format!("{:#?}", Some(&token)),
        "Some(\n    Secret(<redacted>),\n)"
    );
    assert_eq!(token.expose(), "sk-live-1234");
}

#[test]
fn a_redacted_error_drops_its_source() {
    let error = CrampetError::new(Code::Internal, "Couldn't log in.")
        .with_source(std::io::Error::other("hunter2 refused"));
    let redaction = SecretRedaction::new([("PASSWORD", "hunter2")]);
    assert!(std::error::Error::source(&error.redacting(&redaction)).is_none());
}

#[test]
fn a_redacted_error_keeps_where_it_was_made() {
    let error = CrampetError::new(Code::Internal, "Typed hunter2.");
    let redacted = error.redacting(&SecretRedaction::new([("PASSWORD", "hunter2")]));
    assert_eq!(redacted.location(), error.location());
}

#[test]
fn joined_redactions_hide_what_either_does_longest_first() {
    let joined = SecretRedaction::new([("PIN", "1234")]).joined(&SecretRedaction::new([
        ("LONG_PIN", "12345"),
        ("PIN", "1234"),
    ]));
    assert_eq!(
        joined.redacting("1234 12345"),
        "${secrets.PIN} ${secrets.LONG_PIN}"
    );
    let other = SecretRedaction::new([("PIN", "4321")]);
    let repeated = joined.joined(&other).joined(&joined).joined(&other);
    assert_eq!(
        format!("{repeated:?}").matches("secrets.PIN").count(),
        2,
        "one for each value"
    );
}
