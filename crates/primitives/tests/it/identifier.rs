//! Ids: ids wrapping a UUID encode as its string, as the ids wrapping a string do.

use std::collections::BTreeMap;

use crampet_primitives::{FlowId, RunId, SessionId};

#[test]
fn a_uuid_id_encodes_as_its_string_and_decodes_back() {
    // Given a run id and a session id
    let run = RunId::new();
    let session = SessionId::new();

    // When the ids are encoded in a map
    let encoded = serde_json::to_string(&BTreeMap::from([(run.to_string(), session)])).unwrap();

    // Then they decode back, and a run id reads from its string
    assert_eq!(encoded, format!(r#"{{"{run}":"{session}"}}"#));
    let decoded: BTreeMap<String, SessionId> = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded[&run.to_string()], session);
    assert_eq!(
        serde_json::from_str::<RunId>(&format!(r#""{run}""#)).unwrap(),
        run
    );
}

#[test]
fn a_uuid_id_rejects_anything_but_the_hyphenated_form() {
    // When / Then a path and the unhyphenated form are refused, and the hyphenated form is accepted
    assert!(serde_json::from_str::<SessionId>(r#""../elsewhere""#).is_err());
    assert!(serde_json::from_str::<SessionId>(r#""67e5504410b1426f9247bb680e5fe0c8""#).is_err());
    assert!(serde_json::from_str::<SessionId>(r#""67e55044-10b1-426f-9247-bb680e5fe0c8""#).is_ok());
}

#[test]
fn a_uuid_id_prints_in_upper_case() {
    // Given a session id parsed from a hyphenated string
    let id = SessionId::parse("67e55044-10b1-426f-9247-bb680e5fe0c8").unwrap();

    // When / Then it prints in upper case
    assert_eq!(id.to_string(), "67E55044-10B1-426F-9247-BB680E5FE0C8");
}

#[test]
fn a_flow_id_is_well_formed_only_as_dot_separated_segments() {
    // When / Then only dot-separated segments are well formed
    assert!(FlowId::from("auth.sign-in_2").is_well_formed());
    for bad in ["", "auth.", ".auth", "auth..login", "auth/login", "é"] {
        assert!(!FlowId::from(bad).is_well_formed(), "{bad}");
    }
    assert_eq!(
        serde_json::to_string(&FlowId::from("a.b")).unwrap(),
        r#""a.b""#
    );
}
