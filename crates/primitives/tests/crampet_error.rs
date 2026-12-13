//! `CrampetError`.

use std::fmt;

use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, Keyword};

#[test]
fn codable_round_trip() {
    let errors = [
        CrampetError::new(Code::TargetNotFound, "No element matches.")
            .with_hint("Check the identifier."),
        CrampetError::new(Code::Timeout, "Timed out."),
    ];
    for error in errors {
        let data = serde_json::to_string(&error).unwrap();
        assert_eq!(serde_json::from_str::<CrampetError>(&data).unwrap(), error);
    }
}

#[test]
fn code_encodes_as_raw_value() {
    let error = CrampetError::new(Code::TargetNotFound, "m");
    let json = serde_json::to_string(&error).unwrap();
    assert!(json.contains(r#""code":"TARGET_NOT_FOUND""#));
    assert!(!json.contains("hint"));
    // The whole shape, in Swift's `JSONEncoder` key order.
    assert_eq!(json, r#"{"code":"TARGET_NOT_FOUND","message":"m"}"#);
}

#[test]
fn wrapping_keeps_a_crampet_error_and_describes_any_other() {
    #[derive(Debug)]
    struct Other;
    impl fmt::Display for Other {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("disk full")
        }
    }
    impl std::error::Error for Other {}

    let crampet = CrampetError::new(Code::Timeout, "Timed out.").with_hint("Wait longer.");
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
fn raw_values_are_screaming_snake_case() {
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
        // serde spells each code as its raw value.
        assert_eq!(serde_json::to_string(code).unwrap(), format!("\"{raw}\""));
    }
}

#[test]
fn every_code_round_trips_through_its_wire_name() {
    for code in Code::ALL {
        let json = serde_json::to_string(code).unwrap();
        assert_eq!(json, format!("\"{code}\""));
        assert_eq!(serde_json::from_str::<Code>(&json).unwrap(), *code);
    }
}

#[test]
fn description_and_lines_show_the_hint() {
    let error = CrampetError::new(Code::Timeout, "Timed out.").with_hint("Wait longer.");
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
fn a_null_hint_decodes_as_none() {
    let error: CrampetError =
        serde_json::from_str(r#"{"code":"TIMEOUT","message":"m","hint":null}"#).unwrap();
    assert_eq!(error, CrampetError::new(Code::Timeout, "m"));
}

#[test]
fn wrapping_keeps_the_wrapped_error_as_the_source() {
    let io = std::io::Error::other("disk full");
    let error = CrampetError::wrapping(io, Code::StorageFailed);
    let source = std::error::Error::source(&error).expect("the io error");
    assert_eq!(source.to_string(), "disk full");
}

#[test]
fn the_source_is_not_encoded_and_not_compared() {
    let plain = CrampetError::new(Code::Internal, "Couldn't write.");
    let caused = plain.clone().with_source(std::io::Error::other("denied"));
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
fn it_knows_where_it_was_made_through_track_caller_helpers() {
    let line = line!() + 1;
    let error = helper();
    let location = error.location().expect("made in this process");
    assert_eq!((location.file(), location.line()), (file!(), line));
}

#[test]
fn a_decoded_error_has_no_location() {
    let data = serde_json::to_string(&CrampetError::new(Code::Timeout, "Timed out.")).unwrap();
    let decoded: CrampetError = serde_json::from_str(&data).unwrap();
    assert!(decoded.location().is_none());
}

#[test]
fn the_alternate_form_shows_where_and_the_chain_of_causes() {
    let inner = CrampetError::new(Code::StorageFailed, "Couldn't write.")
        .with_source(std::io::Error::other("disk full"));
    let inner_at = inner.location().unwrap();
    let outer = CrampetError::new(Code::Internal, "Couldn't save.").with_source(inner);
    let outer_at = outer.location().unwrap();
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
