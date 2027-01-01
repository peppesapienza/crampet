//! `CrampetError`: its wire shape, its codes, and where it says it was made.

use std::fmt;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword};

#[test]
fn an_error_round_trips_through_json() {
    // Given errors with and without a hint
    let errors = [
        CrampetError::new(Code::TargetNotFound, "No element matches.")
            .with_hint("Check the identifier."),
        CrampetError::new(Code::Timeout, "Timed out."),
    ];

    // When / Then each round-trips through JSON
    for error in errors {
        let data = serde_json::to_string(&error).unwrap();
        assert_eq!(serde_json::from_str::<CrampetError>(&data).unwrap(), error);
    }
}

#[test]
fn an_error_encodes_in_swift_key_order_with_the_code_as_its_raw_value() {
    // Given an error with a code and a message
    let error = CrampetError::new(Code::TargetNotFound, "m");

    // When it is encoded
    let json = serde_json::to_string(&error).unwrap();

    // Then the keys are in Swift's order, and the code is its raw value
    assert_eq!(json, r#"{"code":"TARGET_NOT_FOUND","message":"m"}"#);
}

#[test]
fn wrapping_keeps_a_crampet_error_and_describes_any_other() {
    // Given an error type that isn't a Crampet error
    #[derive(Debug)]
    struct Other;
    impl fmt::Display for Other {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("disk full")
        }
    }
    impl std::error::Error for Other {}

    let crampet = CrampetError::new(Code::Timeout, "Timed out.").with_hint("Wait longer.");

    // When / Then a Crampet error is kept, and any other is described with its code
    assert_eq!(
        CrampetError::wrapping(crampet.clone(), Code::StorageFailed),
        crampet
    );
    assert_eq!(
        CrampetError::wrapping(Other, Code::StorageFailed),
        CrampetError::new(Code::StorageFailed, "disk full")
    );
    assert_eq!(
        CrampetError::wrapping(Other, Code::Internal).code,
        Code::Internal
    );
}

#[test]
fn every_code_is_screaming_snake_case_and_reads_back_from_its_wire_name() {
    // When / Then every code is screaming snake case and reads back from its wire name
    assert_eq!(Code::TargetNotFound.as_str(), "TARGET_NOT_FOUND");
    assert_eq!(
        Code::AgentBackendUnavailable.as_str(),
        "AGENT_BACKEND_UNAVAILABLE"
    );
    for code in Code::ALL {
        let raw = code.as_str();
        let screaming = raw
            .split('_')
            .all(|word| !word.is_empty() && word.chars().all(|c| c.is_ascii_uppercase()));
        assert!(screaming, "{code:?} -> {raw}");
        let json = serde_json::to_string(code).unwrap();
        assert_eq!(json, format!("\"{raw}\""));
        assert_eq!(serde_json::from_str::<Code>(&json).unwrap(), *code);
    }
}

#[test]
fn the_display_and_the_lines_show_the_hint() {
    // Given an error with a hint
    let error = CrampetError::new(Code::Timeout, "Timed out.").with_hint("Wait longer.");

    // When / Then the display and the lines show the hint
    assert_eq!(
        error.to_string(),
        "TIMEOUT: Timed out. (hint: Wait longer.)"
    );
    assert_eq!(error.line(), "TIMEOUT: Timed out.");
    assert_eq!(error.lines(), ["TIMEOUT: Timed out.", "hint: Wait longer."]);
    assert_eq!(
        CrampetError::new(Code::Timeout, "m").lines(),
        ["TIMEOUT: m"]
    );
}

#[test]
fn a_null_hint_decodes_as_no_hint() {
    // When a null hint is decoded
    let error: CrampetError =
        serde_json::from_str(r#"{"code":"TIMEOUT","message":"m","hint":null}"#).unwrap();

    // Then it is the same as no hint
    assert_eq!(error, CrampetError::new(Code::Timeout, "m"));
}

#[test]
fn wrapping_keeps_the_wrapped_error_as_the_source() {
    // Given an io error
    let io = std::io::Error::other("disk full");

    // When it is wrapped
    let error = CrampetError::wrapping(io, Code::StorageFailed);

    // Then the io error is kept as the source
    let source = std::error::Error::source(&error).expect("the io error");
    assert_eq!(source.to_string(), "disk full");
}

#[test]
fn the_source_is_neither_encoded_nor_compared() {
    // Given an error and a copy of it with a source
    let plain = CrampetError::new(Code::Internal, "Couldn't write.");
    let caused = plain.clone().with_source(std::io::Error::other("denied"));

    // When / Then they compare equal and encode the same
    assert_eq!(caused, plain);
    assert_eq!(
        serde_json::to_string(&caused).unwrap(),
        serde_json::to_string(&plain).unwrap()
    );
}

#[track_caller]
fn helper() -> CrampetError {
    CrampetError::new(Code::Internal, "Helped.")
}

#[test]
fn an_error_knows_where_it_was_made_through_a_track_caller_helper() {
    // When a track_caller helper is called
    let line = line!() + 1;
    let error = helper();

    // Then the error's location is this file and line
    let location = error.location().expect("made in this process");
    assert_eq!((location.file(), location.line()), (file!(), line));
}

#[test]
fn a_decoded_error_has_no_location() {
    // Given an error that was encoded
    let data = serde_json::to_string(&CrampetError::new(Code::Timeout, "Timed out.")).unwrap();

    // When it is decoded back
    let decoded: CrampetError = serde_json::from_str(&data).unwrap();

    // Then it has no location
    assert!(decoded.location().is_none());
}

#[test]
fn the_alternate_form_shows_where_and_the_chain_of_causes() {
    // Given an error whose cause is another error
    let inner = CrampetError::new(Code::StorageFailed, "Couldn't write.")
        .with_source(std::io::Error::other("disk full"));
    let inner_at = inner.location().unwrap();
    let outer = CrampetError::new(Code::Internal, "Couldn't save.").with_source(inner);
    let outer_at = outer.location().unwrap();

    // When / Then the alternate form lists each cause with its location
    assert_eq!(outer.to_string(), "INTERNAL: Couldn't save.");
    assert_eq!(
        format!("{outer:#}"),
        format!(
            "INTERNAL: Couldn't save. [at {outer_at}]\
             \n  caused by: STORAGE_FAILED: Couldn't write. [at {inner_at}]\
             \n  caused by: disk full"
        )
    );
}
