//! Ported from `Tests/DriverTests/ElementQueryTests.swift`, case by case.

use crampet_driver_api::{ElementQuery, ElementType, wire};

fn json(query: &ElementQuery) -> String {
    String::from_utf8(wire::encode(query).unwrap()).unwrap()
}

fn decode(text: &str) -> Result<ElementQuery, serde_json::Error> {
    wire::decode(text.as_bytes())
}

#[test]
fn builder_produces_the_wire_shape() {
    assert_eq!(
        json(&ElementQuery::by_identifier("details.close")),
        r#"{"identifier":"details.close"}"#
    );
    assert_eq!(
        json(&ElementQuery::by_label("Pay").of_type(ElementType::BUTTON)),
        r#"{"elementType":"button","label":"Pay"}"#
    );
    assert_eq!(json(&ElementQuery::by_text("Total")), r#"{"text":"Total"}"#);
    assert_eq!(
        json(
            &ElementQuery::by_identifier("row")
                .with_label("Single-use card")
                .at_index(1)
        ),
        r#"{"identifier":"row","index":1,"label":"Single-use card"}"#
    );
}

#[test]
fn modifiers_return_a_copy() {
    let base = ElementQuery::by_label("Pay");
    let narrowed = base.clone().of_type(ElementType::BUTTON).at_index(0);
    assert!(base.element_type().is_none() && base.index().is_none());
    assert_eq!(narrowed.label(), Some("Pay"));
    assert_eq!(narrowed.element_type(), Some(&ElementType::BUTTON));
    assert_eq!(narrowed.index(), Some(0));
}

#[test]
fn failable_init_needs_an_identity_key() {
    assert_eq!(
        ElementQuery::from_fields(None, None, None, None, None),
        None
    );
    assert_eq!(
        ElementQuery::from_fields(Some(ElementType::BUTTON), None, None, None, Some(0)),
        None
    );
    assert_eq!(
        ElementQuery::from_fields(
            Some(ElementType::BUTTON),
            None,
            Some("Pay".into()),
            None,
            None
        ),
        Some(ElementQuery::by_label("Pay").of_type(ElementType::BUTTON))
    );
    assert_eq!(
        ElementQuery::from_fields(None, None, None, Some("Total".into()), Some(2)),
        Some(ElementQuery::by_text("Total").at_index(2))
    );
}

#[test]
fn decoding_without_an_identity_key_throws() {
    for text in [
        "{}",
        r#"{"index":3}"#,
        r#"{"elementType":"button","index":0}"#,
    ] {
        assert!(decode(text).is_err(), "{text}");
    }
}

#[test]
fn decoding_with_an_identity_key_succeeds() {
    assert_eq!(
        decode(r#"{"identifier":"x"}"#).unwrap(),
        ElementQuery::by_identifier("x")
    );
    let query = ElementQuery::by_identifier("row")
        .with_label("Card")
        .with_text("Visa")
        .of_type(ElementType::CELL)
        .at_index(1);
    assert_eq!(decode(&json(&query)).unwrap(), query);
}

#[test]
fn describes_only_the_set_filters() {
    assert_eq!(
        ElementQuery::by_identifier("does.not.exist").to_string(),
        r#"identifier="does.not.exist""#
    );
    assert_eq!(
        ElementQuery::by_label("Pay")
            .of_type(ElementType::BUTTON)
            .to_string(),
        r#"type=button label="Pay""#
    );
    assert_eq!(
        ElementQuery::by_identifier("row")
            .with_label("Card")
            .at_index(1)
            .to_string(),
        r#"identifier="row" label="Card" index=1"#
    );
}
