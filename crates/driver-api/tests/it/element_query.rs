//! `ElementQuery`'s wire form and rules.

use crampet_driver_api::{ElementQuery, ElementType, wire};

fn json(query: &ElementQuery) -> String {
    String::from_utf8(wire::encode(query).unwrap()).unwrap()
}

fn decode(text: &str) -> Result<ElementQuery, serde_json::Error> {
    wire::decode(text.as_bytes())
}

#[test]
fn a_query_writes_and_describes_only_the_filters_that_are_set() {
    // Given queries built from each identity key, with and without narrowing
    for (query, written, described) in [
        (
            ElementQuery::by_identifier("does.not.exist"),
            r#"{"identifier":"does.not.exist"}"#,
            r#"identifier="does.not.exist""#,
        ),
        (
            ElementQuery::by_label("Pay").of_type(ElementType::BUTTON),
            r#"{"elementType":"button","label":"Pay"}"#,
            r#"type=button label="Pay""#,
        ),
        (
            ElementQuery::by_text("Total"),
            r#"{"text":"Total"}"#,
            r#"text="Total""#,
        ),
        (
            ElementQuery::by_identifier("row")
                .with_label("Card")
                .at_index(1),
            r#"{"identifier":"row","index":1,"label":"Card"}"#,
            r#"identifier="row" label="Card" index=1"#,
        ),
    ] {
        // When / Then the wire and the description hold those filters alone
        assert_eq!(json(&query), written);
        assert_eq!(query.to_string(), described);
    }
}

#[test]
fn a_query_without_an_identity_key_cant_be_made_or_decoded() {
    // Given only filters that narrow
    let button = Some(ElementType::BUTTON);

    // When / Then no query is built from them
    assert_eq!(
        ElementQuery::from_fields(None, None, None, None, None),
        None
    );
    assert_eq!(
        ElementQuery::from_fields(button, None, None, None, Some(0)),
        None
    );

    // When / Then none is decoded either
    for text in [
        "{}",
        r#"{"index":3}"#,
        r#"{"elementType":"button","index":0}"#,
    ] {
        assert!(decode(text).is_err(), "{text}");
    }
}

#[test]
fn a_query_with_every_filter_survives_the_wire() {
    // Given a query with all five fields
    let query = ElementQuery::from_fields(
        Some(ElementType::CELL),
        Some("row".into()),
        Some("Card".into()),
        Some("Visa".into()),
        Some(1),
    )
    .unwrap();

    // When it's encoded and decoded
    let decoded = decode(&json(&query)).unwrap();

    // Then nothing is lost
    assert_eq!(decoded, query);
}
