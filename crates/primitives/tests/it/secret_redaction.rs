//! Secret redaction, and `Secret<T>`.

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, RedactingSecrets, Secret, SecretRedaction};

#[test]
fn every_occurrence_of_a_value_is_shown_by_its_name() {
    // When the text is redacted
    let text = "typed hunter2 into the field, then 1234, 1234 and 12341234";
    let redacted = text.redacting_secrets([("PASSWORD", "hunter2"), ("PIN", "1234")]);

    // Then every occurrence is named
    assert_eq!(
        redacted,
        "typed ${secrets.PASSWORD} into the field, then ${secrets.PIN}, ${secrets.PIN} and \
         ${secrets.PIN}${secrets.PIN}"
    );
}

#[test]
fn a_secret_containing_another_is_replaced_whole() {
    // Given a secret that contains another
    let secrets = [
        ("PIN", "1234"),
        ("LONG_PIN", "12345"),
        ("TOKEN", "abc"),
        ("LONG_TOKEN", "xabcx"),
    ];

    // When / Then the longer value is replaced whole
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
    // When / Then the earlier of two overlapping values wins
    assert_eq!(
        "abcdef".redacting_secrets([("A", "abcd"), ("B", "cdef")]),
        "${secrets.A}ef"
    );
}

#[test]
fn equal_length_values_are_decided_by_name_whatever_the_order() {
    // Two secrets with the same value show the same name, whatever the input's order.
    // When / Then the name decides between equal values
    for secrets in [
        [("B", "same"), ("A", "same")],
        [("A", "same"), ("B", "same")],
    ] {
        assert_eq!("same".redacting_secrets(secrets), "${secrets.A}");
    }
}

#[test]
fn a_replacement_is_never_rescanned() {
    // Given a secret whose placeholder contains another's value
    let secrets = [("ONE", "one"), ("OTHER", "ONE")];

    // When / Then the replacement is never rescanned
    assert_eq!("one".redacting_secrets(secrets), "${secrets.ONE}");
    assert_eq!(
        "one ONE".redacting_secrets(secrets),
        "${secrets.ONE} ${secrets.OTHER}"
    );
}

#[test]
fn empty_values_are_skipped() {
    // Given an empty value next to a real one
    let secrets = [("EMPTY", ""), ("ONE", "1")];

    // When / Then the empty value is skipped
    assert_eq!("unchanged".redacting_secrets([("EMPTY", "")]), "unchanged");
    assert_eq!("a1b".redacting_secrets(secrets), "a${secrets.ONE}b");
    assert!(SecretRedaction::new([("EMPTY", "")]).is_empty());
}

#[test]
fn text_with_no_secret_in_it_is_returned_unchanged() {
    // When / Then text with no secret is returned unchanged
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
    // When / Then matching is case sensitive
    assert_eq!(
        "Hunter2 hunter2".redacting_secrets([("P", "hunter2")]),
        "Hunter2 ${secrets.P}"
    );
}

#[test]
fn a_truncated_value_is_shown_by_name_too() {
    // Given a secret and a truncated version of it
    let redaction = SecretRedaction::new([("LONG", "0123456789abcdefghij"), ("SHORT", "0123")])
        .matching_truncations(18, "...");

    // When / Then a truncated value is named too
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
fn a_redaction_debug_shows_placeholders_never_values() {
    // Given two secrets
    let redaction = SecretRedaction::new([("B", "hunter2"), ("A", "1234")]);

    // When / Then the debug output names them and shows no value
    assert_eq!(
        format!("{redaction:?}"),
        "SecretRedaction(${secrets.A}, ${secrets.B})"
    );
}

#[test]
fn an_error_is_redacted_in_message_and_hint() {
    // Given an error whose message and hint hold a secret
    let redaction = SecretRedaction::new([("PIN", "1234")]);
    let error = CrampetError::new(Code::TargetNotFound, "typed 1234").with_hint("not 1234");

    // When it is redacted
    let redacted = error.redacting(&redaction);

    // Then the message and hint name the secret
    assert_eq!(
        redacted,
        CrampetError::new(Code::TargetNotFound, "typed ${secrets.PIN}")
            .with_hint("not ${secrets.PIN}")
    );
}

#[test]
fn a_secret_never_prints_its_value_but_can_be_exposed_on_purpose() {
    // Given a secret
    let token = Secret::new(String::from("sk-live-1234"));

    // When / Then it debug-prints as redacted, and exposes its value only when asked
    assert_eq!(format!("{token:?}"), "Secret(<redacted>)");
    assert_eq!(
        format!("{:#?}", Some(&token)),
        "Some(\n    Secret(<redacted>),\n)"
    );
    assert_eq!(token.expose(), "sk-live-1234");
}

#[test]
fn a_redacted_error_drops_its_source() {
    // Given an error whose source holds a secret
    let error = CrampetError::new(Code::Internal, "Couldn't log in.")
        .with_source(std::io::Error::other("hunter2 refused"));
    let redaction = SecretRedaction::new([("PASSWORD", "hunter2")]);

    // When it is redacted
    let redacted = error.redacting(&redaction);

    // Then the source is dropped
    assert!(std::error::Error::source(&redacted).is_none());
}

#[test]
fn a_redacted_error_keeps_where_it_was_made() {
    // Given an error with a secret in its message
    let error = CrampetError::new(Code::Internal, "Typed hunter2.");

    // When it is redacted
    let redacted = error.redacting(&SecretRedaction::new([("PASSWORD", "hunter2")]));

    // Then its location is kept
    assert_eq!(redacted.location(), error.location());
}

#[test]
fn a_joined_redaction_hides_what_either_does_longest_first_and_lists_each_value_once() {
    // Given two redactions that share a value
    let joined = SecretRedaction::new([("PIN", "1234")]).joined(&SecretRedaction::new([
        ("LONG_PIN", "12345"),
        ("PIN", "1234"),
    ]));

    // When / Then the joined one hides both, longest first
    assert_eq!(
        joined.redacting("1234 12345"),
        "${secrets.PIN} ${secrets.LONG_PIN}"
    );

    // When the same value is joined again, and another value is added
    let other = SecretRedaction::new([("PIN", "4321")]);
    let repeated = joined.joined(&other).joined(&joined).joined(&other);

    // Then each value is listed once
    assert_eq!(
        format!("{repeated:?}").matches("secrets.PIN").count(),
        2,
        "one for each value"
    );
}
