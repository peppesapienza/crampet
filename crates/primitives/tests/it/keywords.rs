//! Keywords encode as their words. Swift has one spelling (`rawValue` and `Codable` agree); here
//! `Keyword::as_str` and serde's names are two, so they're checked to agree.

use crampet_primitives::error::Code;
use crampet_primitives::{Keyword, Listed, Permission, Platform, Role, permission};

fn serde_matches_keywords<K: Keyword + serde::Serialize + std::fmt::Debug>() {
    for case in K::ALL {
        assert_eq!(
            serde_json::to_string(case).unwrap(),
            format!("\"{}\"", case.as_str())
        );
        assert_eq!(
            K::from_keyword(case.as_str()).map(K::as_str),
            Some(case.as_str())
        );
    }
}

#[test]
fn every_keyword_encodes_as_its_word_and_reads_back() {
    // When / Then every keyword encodes as its word and reads back
    serde_matches_keywords::<Code>();
    serde_matches_keywords::<Role>();
    serde_matches_keywords::<Platform>();
    serde_matches_keywords::<Permission>();
    serde_matches_keywords::<permission::State>();
    assert_eq!(Role::ALL.len(), 34);
    assert_eq!(Code::ALL.len(), 33);
    assert_eq!(Role::from_keyword("Button"), None);
}

#[test]
fn names_are_listed_with_and() {
    // When / Then a list of names is joined with commas and 'and'
    assert_eq!(Vec::<String>::new().listed(), "");
    assert_eq!(["a"].listed(), "a");
    assert_eq!(["a", "b"].listed(), "a and b");
    assert_eq!(["a", "b", "c"].listed(), "a, b and c");
}
