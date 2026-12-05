//! The canonical writer (O4): the same flow always gives the same text, and a patch a minimal
//! diff. Its output is a contract (13 §2): `tests/golden.rs` checks it against every flow in the
//! repo.

use std::collections::BTreeMap;
use std::fmt;

use crampet_primitives::Keyword;
use crampet_yaml::Writer;

use crate::app_launch::AppLaunch;
use crate::flow::Flow;
use crate::format::{AlertAction, PermissionGrant};
use crate::selector::{ElementSelector, Relation, TextMatch};
use crate::step::{Action, AlertResponse, ScrollUntilVisible, Step, Target};
use crate::template::Template;

impl Flow {
    /// The flow in canonical form (fixed key order and layout, defaults left out):
    /// `Flow::parse(&flow.yaml(), None)` is `flow`.
    ///
    /// Block mappings go down to each action's arguments; selectors, lists and small mappings are
    /// one line in flow style. Values from the app or the user (selector strings, typed text,
    /// launch arguments) are always double-quoted; names only when plain YAML would misread them.
    /// Comments aren't kept (O4); notes go in `note`.
    pub fn yaml(&self) -> String {
        let mut writer = Writer::new();
        write_flow(&mut writer, self);
        writer.text()
    }
}

/// As a flow file writes it: `{ role: button, label: "Continue" }`.
impl fmt::Display for ElementSelector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&selector(self))
    }
}

/// As a flow file writes it: `"Continue"`, `{ contains: "card" }`.
impl fmt::Display for TextMatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&text_match(self))
    }
}

fn write_flow(writer: &mut Writer, flow: &Flow) {
    writer.line(0, "crampet", Some(&Flow::FORMAT_VERSION.to_string()));
    writer.line(0, "id", Some(&Writer::plain(flow.id.as_str())));
    writer.line(0, "name", Some(&Writer::plain(&flow.name)));
    writer.line(0, "intent", Some(&Writer::plain(&flow.intent)));
    if !flow.tags.is_empty() {
        writer.line(0, "tags", Some(&flow_plain_list(&flow.tags)));
    }
    if !flow.environments.is_empty() {
        writer.line(0, "env", Some(&flow_plain_list(&flow.environments)));
    }
    let preconditions = &flow.preconditions;
    if !preconditions.is_empty() {
        writer.line(0, "preconditions", None);
        if let Some(launch) = &preconditions.launch_app {
            write_launch(writer, launch, 1);
        }
        if !preconditions.permissions.is_empty() {
            let mut permissions: Vec<_> = preconditions.permissions.iter().collect();
            permissions.sort_by_key(|(permission, _)| permission.as_str());
            let pairs: Vec<(&str, &str)> = permissions
                .into_iter()
                .map(|(permission, state)| {
                    (permission.as_str(), PermissionGrant::from(*state).as_str())
                })
                .collect();
            writer.line(1, "permissions", Some(&Writer::map(&pairs)));
        }
        if let Some(prompts) = preconditions.system_prompts {
            writer.line(1, "systemPrompts", Some(prompts.as_str()));
        }
    }
    writer.line(0, "steps", None);
    for step in &flow.steps {
        write_step(writer, step);
    }
}

fn write_step(writer: &mut Writer, step: &Step) {
    writer.item(1, "id", &Writer::plain(step.id.as_str()));
    writer.line(2, "intent", Some(&Writer::plain(&step.intent)));
    write_action(writer, &step.action, 2);
    if step.is_optional {
        writer.line(2, "optional", Some("true"));
    }
    if let Some(timeout) = step.timeout {
        writer.line(2, "timeoutMs", Some(&timeout.as_millis().to_string()));
    }
    if step.is_locked {
        writer.line(2, "locked", Some("true"));
    }
    if let Some(note) = &step.note {
        writer.line(2, "note", Some(&Writer::plain(note)));
    }
}

fn write_action(writer: &mut Writer, action: &Action, level: usize) {
    let kind = action.kind().as_str();
    match action {
        Action::LaunchApp(launch) => write_launch(writer, launch, level),
        Action::TapOn(target) => {
            writer.line(level, kind, None);
            write_target(writer, target, level + 1);
        }
        Action::InputText(input) => {
            writer.line(level, kind, None);
            if let Some(target) = &input.target {
                write_target(writer, target, level + 1);
            }
            writer.line(level + 1, "text", Some(&quoted(&input.text)));
            if input.mode != crate::step::Mode::default() {
                writer.line(level + 1, "mode", Some(input.mode.as_str()));
            }
        }
        Action::HideKeyboard => writer.line(level, kind, Some("{}")),
        Action::ScrollUntilVisible(scroll) => {
            writer.line(level, kind, None);
            write_target(writer, &scroll.target, level + 1);
            if scroll.direction != crate::step::Direction::default() {
                writer.line(level + 1, "direction", Some(scroll.direction.as_str()));
            }
            if scroll.max_scrolls != ScrollUntilVisible::DEFAULT_MAX_SCROLLS {
                writer.line(
                    level + 1,
                    "maxScrolls",
                    Some(&scroll.max_scrolls.to_string()),
                );
            }
        }
        Action::WaitFor(wait) => {
            writer.line(level, kind, None);
            writer.line(level + 1, "selector", Some(&selector(&wait.selector)));
            if wait.state != crate::step::WaitState::default() {
                writer.line(level + 1, "state", Some(wait.state.as_str()));
            }
        }
        Action::AssertVisible(element) | Action::AssertNotVisible(element) => {
            writer.line(level, kind, None);
            writer.line(level + 1, "selector", Some(&selector(element)));
        }
        Action::AssertText(assertion) => {
            writer.line(level, kind, None);
            writer.line(level + 1, "selector", Some(&selector(&assertion.selector)));
            writer.line(
                level + 1,
                assertion.expected.key(),
                Some(&Writer::quoted(&assertion.expected.source())),
            );
        }
        Action::HandleAlert(response) => {
            writer.line(level, kind, None);
            writer.line(
                level + 1,
                "action",
                Some(AlertAction::from(response).as_str()),
            );
            if let AlertResponse::Tap(button) = response {
                writer.line(level + 1, "button", Some(&Writer::quoted(button)));
            }
        }
        Action::RunFlow(call) => {
            writer.line(level, kind, None);
            writer.line(
                level + 1,
                "ref",
                Some(&Writer::plain(call.reference.as_str())),
            );
            if !call.vars.is_empty() {
                writer.line(level + 1, "vars", Some(&templates(&call.vars)));
            }
        }
    }
}

fn write_launch(writer: &mut Writer, launch: &AppLaunch, level: usize) {
    let key = "launchApp";
    if !launch.clear_state && launch.arguments.is_empty() && launch.environment.is_empty() {
        writer.line(level, key, Some("{}"));
        return;
    }
    writer.line(level, key, None);
    if launch.clear_state {
        writer.line(level + 1, "clearState", Some("true"));
    }
    if !launch.arguments.is_empty() {
        let arguments: Vec<String> = launch.arguments.iter().map(quoted).collect();
        writer.line(level + 1, "arguments", Some(&Writer::list(&arguments)));
    }
    if !launch.environment.is_empty() {
        writer.line(
            level + 1,
            "environment",
            Some(&templates(&launch.environment)),
        );
    }
}

fn write_target(writer: &mut Writer, target: &Target, level: usize) {
    writer.line(level, "selector", Some(&selector(&target.selector)));
    if !target.fallbacks.is_empty() {
        let fallbacks: Vec<String> = target.fallbacks.iter().map(selector).collect();
        writer.line(level, "fallbacks", Some(&Writer::list(&fallbacks)));
    }
}

// Flow-style values

fn selector(selector: &ElementSelector) -> String {
    if let Some(point) = selector.point {
        let point = Writer::map(&[("x", swift_double(point.x)), ("y", swift_double(point.y))]);
        return Writer::map(&[("point", point)]);
    }
    let mut pairs: Vec<(&str, String)> = Vec::new();
    if let Some(identifier) = &selector.identifier {
        pairs.push(("id", text_match(identifier)));
    }
    if let Some(role) = selector.role {
        pairs.push(("role", role.as_str().to_owned()));
    }
    if let Some(label) = &selector.label {
        pairs.push(("label", text_match(label)));
    }
    if let Some(text) = &selector.text {
        pairs.push(("text", text_match(text)));
    }
    if let Some(value) = &selector.value {
        pairs.push(("value", text_match(value)));
    }
    if let Some(index) = selector.index {
        pairs.push(("index", index.to_string()));
    }
    for relation in Relation::ALL {
        if let Some(anchor) = selector.relations.get(relation) {
            pairs.push((relation.as_str(), self::selector(anchor)));
        }
    }
    Writer::map(&pairs)
}

fn text_match(text_match: &TextMatch) -> String {
    let quoted = Writer::quoted(&text_match.source());
    if let TextMatch::Equals(_) = text_match {
        return quoted;
    }
    Writer::map(&[(text_match.key(), quoted)])
}

fn templates(values: &BTreeMap<String, Template>) -> String {
    // A `BTreeMap` iterates in key order, as Swift's writer sorts them.
    let pairs: Vec<(String, String)> = values
        .iter()
        .map(|(key, value)| (Writer::flow_plain(key), quoted(value)))
        .collect();
    Writer::map(&pairs)
}

fn flow_plain_list(values: &[String]) -> String {
    let items: Vec<String> = values
        .iter()
        .map(|value| Writer::flow_plain(value))
        .collect();
    Writer::list(&items)
}

fn quoted(template: &Template) -> String {
    Writer::quoted(&template.to_string())
}

/// A `Double` as Swift's `description` spells it, which the Swift writer interpolates: the
/// shortest digits that read back as the same value (as Rust's), in decimal from 1e-4 up to 2^53
/// (`0.5`, `1.0`), else in exponent form with a signed, two-digit exponent (`1e-05`, `1e+16`).
pub(crate) fn swift_double(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_owned();
    }
    if value.is_infinite() {
        return if value < 0.0 { "-inf" } else { "inf" }.to_owned();
    }
    let magnitude = value.abs();
    // 2^53, the largest integer every smaller one is exact below.
    let decimal = magnitude == 0.0 || (1e-4..=9_007_199_254_740_992.0).contains(&magnitude);
    if decimal {
        // `{:?}` is decimal in this range, with `.0` on whole numbers, as Swift is.
        return format!("{value:?}");
    }
    // `{:e}` gives the same shortest digits as `1.5e-5`; Swift writes the exponent signed, with
    // at least two digits.
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("`{:e}` always has an exponent");
    let exponent: i32 = exponent.parse().expect("`{:e}`'s exponent is a number");
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{mantissa}e{sign}{:02}", exponent.unsigned_abs())
}

#[cfg(test)]
mod tests {
    use super::swift_double;

    /// Swift 6.4's `"\(double)"` for each value, printed once by a throwaway Swift script.
    #[test]
    fn spells_doubles_as_swift_does() {
        let cases: [(f64, &str); 29] = [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (0.5, "0.5"),
            (0.82, "0.82"),
            (0.1, "0.1"),
            (0.0001, "0.0001"),
            (0.00012, "0.00012"),
            (0.00001, "1e-05"),
            (0.000_015, "1.5e-05"),
            (1e-10, "1e-10"),
            (123_456.789, "123456.789"),
            (9_007_199_254_740_992.0, "9007199254740992.0"),
            (9_007_199_254_740_994.0, "9.007199254740994e+15"),
            (1e16, "1e+16"),
            (1.5e16, "1.5e+16"),
            (1e17, "1e+17"),
            (1e300, "1e+300"),
            (5e-324, "5e-324"),
            (0.333_333_333_333_333_3, "0.3333333333333333"),
            (2.0 / 3.0, "0.6666666666666666"),
            (1e15, "1000000000000000.0"),
            (123.0, "123.0"),
            (1e-4, "0.0001"),
            (9.999e-5, "9.999e-05"),
            (1_234_567_890_123_456.7, "1234567890123456.8"),
            (4_503_599_627_370_496.5, "4503599627370496.0"),
            (9_007_199_254_740_991.0, "9007199254740991.0"),
            (18_014_398_509_481_984.0, "1.8014398509481984e+16"),
        ];
        for (value, swift) in cases {
            assert_eq!(swift_double(value), swift, "{value:e}");
        }
    }
}
