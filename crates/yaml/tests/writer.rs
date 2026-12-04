//! `YAMLWriting` has no Swift tests of its own (`FlowWritingTests` and `ProjectConfigTests` pin
//! it through the models); these pin its spelling rules directly.

use crampet_yaml::Writer;

#[test]
fn plain_text_stays_unquoted() {
    for text in [
        "Sign in",
        "auth.sign-in",
        "_private",
        "Grade B, maybe",
        "iPhone 17",
        "café (new)",
    ] {
        assert_eq!(Writer::plain(text), text);
    }
}

#[test]
fn text_plain_yaml_would_misread_is_quoted() {
    let cases = [
        ("", r#""""#),
        ("true", r#""true""#),
        ("No", r#""No""#),
        ("y", r#""y""#),
        ("null", r#""null""#),
        ("17", r#""17""#),
        ("-flag", r#""-flag""#),
        ("trailing ", r#""trailing ""#),
        ("two  spaces", r#""two  spaces""#),
        ("Grade B: soon", r#""Grade B: soon""#),
        ("#tag", r##""#tag""##),
        ("${vars.EMAIL}", r#""${vars.EMAIL}""#),
    ];
    for (text, spelled) in cases {
        assert_eq!(Writer::plain(text), spelled, "{text}");
    }
}

#[test]
fn commas_need_quotes_only_inside_flow_collections() {
    assert_eq!(Writer::plain("a, b"), "a, b");
    assert_eq!(Writer::flow_plain("a, b"), r#""a, b""#);
    assert_eq!(Writer::flow_plain("iPhone 17"), "iPhone 17");
}

#[test]
fn quoting_escapes_like_json() {
    assert_eq!(
        Writer::quoted("say \"hi\"\\\n\t\r"),
        r#""say \"hi\"\\\n\t\r""#
    );
    assert_eq!(Writer::quoted("\u{1}\u{7F}é"), "\"\\u0001\\u007Fé\"");
}

#[test]
fn lines_items_and_flow_collections_have_a_fixed_layout() {
    let mut writer = Writer::new();
    writer.line(0, "crampet", Some("0"));
    writer.line(0, "steps", None);
    writer.item(1, "id", "s1");
    writer.line(2, "tapOn", None);
    writer.line(
        3,
        "selector",
        Some(&Writer::map(&[("id", Writer::quoted("a"))])),
    );
    writer.line(0, "tags", Some(&Writer::list(&["auth", "smoke"])));
    writer.line(0, "empty", Some(&Writer::map::<&str, &str>(&[])));
    assert_eq!(
        writer.text(),
        "crampet: 0\nsteps:\n  - id: s1\n    tapOn:\n      selector: { id: \"a\" }\ntags: [auth, smoke]\nempty: {  }\n"
    );
}
