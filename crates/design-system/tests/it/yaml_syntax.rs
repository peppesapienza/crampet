//! The YAML highlighter's tokens.

use crampet_design_system::code::yaml_syntax;

fn tokens(text: &str) -> Vec<String> {
    yaml_syntax::tokens(text)
        .into_iter()
        .map(|token| format!("{}:{}", token.kind.name(), &text[token.range]))
        .collect()
}

#[test]
fn keys_and_their_values() {
    // When / Then keys, values, strings and comments are told apart
    assert_eq!(tokens("crampet: 0\n"), ["key:crampet", "value:0"]);
    assert_eq!(tokens("  - id: s1"), ["key:id", "string:s1"]);
    assert_eq!(
        tokens("name: Sign in with a one-time code"),
        ["key:name", "string:Sign in with a one-time code"]
    );
    assert_eq!(tokens("steps:"), ["key:steps"]);
    assert_eq!(
        tokens("    clearState: true # why"),
        ["key:clearState", "value:true", "comment:# why"]
    );
}

#[test]
fn flow_collections_keep_plain_values_uncoloured() {
    // When / Then only keys and quoted strings are coloured
    assert_eq!(tokens("tags: [smoke, auth]"), ["key:tags"]);
    assert_eq!(
        tokens(r#"    selector: { id: "welcome.signIn" }"#),
        ["key:selector", "key:id", r#"string:"welcome.signIn""#]
    );
    assert_eq!(
        tokens(r#"    selector: { role: button, label: "Go" }"#),
        ["key:selector", "key:role", "key:label", r#"string:"Go""#]
    );
}

#[test]
fn quotes_hide_what_looks_like_syntax() {
    // When / Then quoted text is one string, even unterminated
    assert_eq!(
        tokens(r#"note: "a: b # not a comment \" still""#),
        ["key:note", r#"string:"a: b # not a comment \" still""#]
    );
    assert_eq!(tokens("text: 'it''s'"), ["key:text", "string:'it''s'"]);
    assert_eq!(
        tokens(r#"text: "unterminated"#),
        ["key:text", r#"string:"unterminated"#]
    );
}

#[test]
fn an_apostrophe_in_a_plain_value_is_not_a_quote() {
    // When / Then it stays part of the value
    assert_eq!(
        tokens("intent: Enter the test user's email"),
        ["key:intent", "string:Enter the test user's email"]
    );
    assert_eq!(tokens("tags: [user's]"), ["key:tags"]);
}

#[test]
fn a_url_is_a_value_not_a_key() {
    // When / Then its colon starts no key
    assert_eq!(
        tokens("link: http://example.com"),
        ["key:link", "string:http://example.com"]
    );
}
