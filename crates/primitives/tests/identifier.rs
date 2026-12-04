//! Ported from `Tests/PrimitivesTests/IdentifierTests.swift`: ids wrapping a UUID encode as its
//! string, as the ids wrapping a string do.

use std::collections::BTreeMap;

use crampet_primitives::{FlowId, RunId, SessionId};

#[test]
fn uuid_ids_encode_as_their_string() {
    let run = RunId::new();
    let session = SessionId::new();

    let encoded = serde_json::to_string(&BTreeMap::from([(run.to_string(), session)])).unwrap();

    assert_eq!(encoded, format!(r#"{{"{run}":"{session}"}}"#));
    let decoded: BTreeMap<String, SessionId> = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded[&run.to_string()], session);
    assert_eq!(
        serde_json::from_str::<RunId>(&format!(r#""{run}""#)).unwrap(),
        run
    );
}

#[test]
fn uuid_ids_reject_anything_else() {
    assert!(serde_json::from_str::<SessionId>(r#""../elsewhere""#).is_err());
    // Foundation reads only the hyphenated form, in either case.
    assert!(serde_json::from_str::<SessionId>(r#""67e5504410b1426f9247bb680e5fe0c8""#).is_err());
    assert!(serde_json::from_str::<SessionId>(r#""67e55044-10b1-426f-9247-bb680e5fe0c8""#).is_ok());
}

#[test]
fn uuid_ids_print_in_upper_case() {
    let id = SessionId::parse("67e55044-10b1-426f-9247-bb680e5fe0c8").unwrap();
    assert_eq!(id.to_string(), "67E55044-10B1-426F-9247-BB680E5FE0C8");
}

#[test]
fn flow_ids_are_dot_separated_segments() {
    assert!(FlowId::from("auth.sign-in_2").is_well_formed());
    for bad in ["", "auth.", ".auth", "auth..login", "auth/login", "é"] {
        assert!(!FlowId::from(bad).is_well_formed(), "{bad}");
    }
    assert_eq!(
        serde_json::to_string(&FlowId::from("a.b")).unwrap(),
        r#""a.b""#
    );
}
