//! Every token equals the Swift build's (#302): `tests/golden/tokens.json`, which
//! `tests/golden/generate.swift` wrote from `packages/ui`'s `DesignSystem`. Each table is compared both
//! ways, so a token added on one side only fails too.

use std::collections::BTreeMap;

use crampet_design_system::tokens::{
    Appearance, ColorToken, Radius, Space, Stroke, TextStyle, WASH_OPACITY, color::hex_string,
    motion,
};
use gpui::{FontWeight, Pixels};
use serde_json::Value;

fn golden() -> Value {
    let text = include_str!("golden/tokens.json");
    serde_json::from_str(text).expect("tokens.json")
}

fn object<'a>(value: &'a Value, key: &str) -> &'a serde_json::Map<String, Value> {
    value[key]
        .as_object()
        .unwrap_or_else(|| panic!("{key} in tokens.json"))
}

fn number(value: &Value) -> f64 {
    value.as_f64().expect("a number")
}

/// A table of points against its golden, by name.
fn assert_points(golden: &Value, key: &str, rust: &[(&str, Pixels)]) {
    let swift: BTreeMap<&str, f64> = object(golden, key)
        .iter()
        .map(|(name, value)| (name.as_str(), number(value)))
        .collect();
    let rust: BTreeMap<&str, f64> = rust
        .iter()
        .map(|(name, value)| (*name, f64::from(f32::from(*value))))
        .collect();
    assert_eq!(rust, swift, "{key}");
}

#[test]
fn every_colour_matches_in_both_appearances() {
    let golden = golden();
    let colors = object(&golden, "colors");
    let names: Vec<&str> = ColorToken::ALL.iter().map(|token| token.name()).collect();
    let mut swift: Vec<&str> = colors.keys().map(String::as_str).collect();
    let mut rust = names.clone();
    swift.sort_unstable();
    rust.sort_unstable();
    assert_eq!(rust, swift, "the same tokens");
    for token in ColorToken::ALL {
        for appearance in Appearance::ALL {
            let expected = &colors[token.name()][appearance.name()];
            assert_eq!(
                hex_string(token.hex(appearance)),
                expected["hex"].as_str().unwrap(),
                "{} {}",
                token.name(),
                appearance.name()
            );
            let alpha = token.rgba(appearance).a;
            assert!((f64::from(alpha) - number(&expected["alpha"])).abs() < 1e-6);
        }
    }
}

#[test]
fn the_wash_is_the_same_tint() {
    assert!((f64::from(WASH_OPACITY) - number(&golden()["washOpacity"])).abs() < 1e-6);
}

#[test]
fn every_space_step_radius_and_stroke_matches() {
    let golden = golden();
    assert_points(&golden, "space", &Space::ALL);
    assert_points(&golden, "radius", &Radius::ALL);
    assert_points(&golden, "stroke", &Stroke::ALL);
}

fn weight_name(weight: FontWeight) -> &'static str {
    match weight {
        FontWeight::THIN => "thin",
        FontWeight::LIGHT => "light",
        FontWeight::NORMAL => "regular",
        FontWeight::MEDIUM => "medium",
        FontWeight::SEMIBOLD => "semibold",
        FontWeight::BOLD => "bold",
        FontWeight::BLACK => "black",
        _ => "other",
    }
}

#[test]
fn every_text_style_has_the_size_weight_and_line_height() {
    let golden = golden();
    let styles = object(&golden, "type");
    let mut swift: Vec<&str> = styles.keys().map(String::as_str).collect();
    let mut rust: Vec<&str> = TextStyle::ALL.iter().map(|style| style.name()).collect();
    swift.sort_unstable();
    rust.sort_unstable();
    assert_eq!(rust, swift, "the same styles");
    for style in TextStyle::ALL {
        let expected = &styles[style.name()];
        let name = style.name();
        assert_eq!(
            f64::from(f32::from(style.size())),
            number(&expected["size"]),
            "{name} size"
        );
        assert_eq!(
            weight_name(style.weight()),
            expected["weight"].as_str().unwrap(),
            "{name} weight"
        );
        assert_eq!(
            f64::from(f32::from(style.line_height())),
            number(&expected["lineHeight"]),
            "{name} line height"
        );
    }
}

#[test]
fn every_duration_matches() {
    let golden = golden();
    let swift: BTreeMap<&str, Vec<f64>> = object(&golden, "durations")
        .iter()
        .map(|(file, values)| {
            let values = values.as_array().unwrap().iter().map(number).collect();
            (file.as_str(), values)
        })
        .collect();
    let mut rust: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for (file, duration) in motion::ALL {
        rust.entry(file).or_default().push(duration.as_secs_f64());
    }
    assert_eq!(rust, swift);
}
