//! Reading flow files, and refusing invalid ones.

#![allow(clippy::too_many_lines, reason = "a test keeps its cases in one place")]

use crate::support;

use std::time::Duration;

use crampet_flows::{
    Action, AlertResponse, AppLaunch, Direction, Flow, Grade, Kind, Mode, Part, Relation,
    SelectorKeys, TextMatch, Variable,
};
use crampet_primitives::error::Code;
use crampet_primitives::{Permission, Role, permission};
use support::{by_id, equals, selector, sign_in_text};

#[test]
fn the_fixture_flow_reads() {
    // When the fixture flow is read
    let flow = Flow::parse(&sign_in_text(), None).unwrap();

    // Then its header and preconditions are there
    assert_eq!(flow.id.as_str(), "auth.sign-in-open-settings");
    assert_eq!(flow.tags, ["smoke", "auth"]);
    assert_eq!(flow.environments, [] as [std::string::String; 0]);
    let launch = flow.preconditions.launch_app.as_ref().unwrap();
    assert!(launch.clear_state);
    let arguments: Vec<String> = launch.arguments.iter().map(ToString::to_string).collect();
    assert_eq!(arguments, ["-crampetTestMode", "-crampetDisableAnimations"]);

    // And its steps, with their grades and locks
    let ids: Vec<&str> = flow.steps.iter().map(|step| step.id.as_str()).collect();
    assert_eq!(ids, ["s1", "s2", "s3", "s4", "s5", "s6"]);
    let grades: Vec<Option<Grade>> = flow.steps.iter().map(crampet_flows::Step::grade).collect();
    assert_eq!(
        grades,
        [Grade::A, Grade::A, Grade::A, Grade::B, Grade::B, Grade::A].map(Some)
    );
    let locked: Vec<&str> = flow
        .steps
        .iter()
        .filter(|step| step.is_locked)
        .map(|step| step.id.as_str())
        .collect();
    assert_eq!(locked, ["s6"]);

    // And the first step's selector and fallback
    assert_first_tap_and_password(&flow);
}

fn assert_first_tap_and_password(flow: &Flow) {
    let Action::TapOn(sign_in) = &flow.steps[0].action else {
        panic!("s1 isn't tapOn");
    };
    assert_eq!(sign_in.selector, by_id("welcome.signIn"));
    assert_eq!(
        sign_in.fallbacks,
        [selector(SelectorKeys {
            role: Some(Role::Button),
            label: Some(equals("Sign in")),
            ..SelectorKeys::default()
        })]
    );

    // And the password is a secret reference
    let Action::InputText(password) = &flow.steps[2].action else {
        panic!("s3 isn't inputText");
    };
    assert_eq!(
        password.text.parts,
        [Part::Variable(Variable::Secret(
            "TEST_USER_PASSWORD".to_owned()
        ))]
    );
    assert_eq!(password.mode, Mode::Replace);
}

const EVERY_ACTION: &str = r#"crampet: 0
id: everything
name: Every core action
intent: Exercise the reader
env: [staging]
preconditions:
  launchApp: {}
  permissions: { notifications: deny, camera: allow }
steps:
  - id: relaunch
    intent: Relaunch with an API URL
    launchApp:
      environment: { API_URL: "https://staging.example.com", TOKEN: "${secrets.API_TOKEN}" }
  - id: type
    intent: Append to the focused field
    inputText:
      text: "more"
      mode: append
  - id: keyboard
    intent: Hide the keyboard
    hideKeyboard: {}
  - id: scroll
    intent: Find row 27
    scrollUntilVisible:
      selector: { text: "Row 27", childOf: { id: "list" } }
      direction: up
      maxScrolls: 30
  - id: spinner
    intent: Loading finishes
    waitFor:
      selector: { role: indicator }
      state: absent
    timeoutMs: 20000
  - id: gone
    intent: The error is gone
    assertNotVisible:
      selector: { id: "error" }
  - id: total
    intent: The total is shown
    assertText:
      selector: { id: "total" }
      matches: "^\\$\\d+\\.\\d{2}$"
  - id: delete
    intent: Confirm the deletion
    handleAlert:
      action: tap
      button: "Delete"
  - id: login
    intent: Be signed in
    runFlow:
      ref: auth.login
      vars: { USER: "qa+${run.id}@example.com" }
    optional: false
    note: plain note, with a comma"#;

#[test]
fn every_core_action_reads() {
    // When a flow with every action is read
    let flow = Flow::parse(EVERY_ACTION, None).unwrap();

    // Then its preconditions and kinds of step are there

    assert_eq!(flow.environments, ["staging"]);
    assert_eq!(
        flow.preconditions.permissions,
        [
            (Permission::Notifications, permission::State::Denied),
            (Permission::Camera, permission::State::Granted),
        ]
        .into()
    );
    assert_eq!(flow.preconditions.launch_app, Some(AppLaunch::default()));
    let kinds: Vec<Kind> = flow.steps.iter().map(|step| step.action.kind()).collect();
    assert_eq!(
        kinds,
        [
            Kind::LaunchApp,
            Kind::InputText,
            Kind::HideKeyboard,
            Kind::ScrollUntilVisible,
            Kind::WaitFor,
            Kind::AssertNotVisible,
            Kind::AssertText,
            Kind::HandleAlert,
            Kind::RunFlow,
        ]
    );
    assert_eq!(
        flow.step("spinner").unwrap().timeout,
        Some(Duration::from_secs(20))
    );
    assert_eq!(
        flow.step("delete").unwrap().action,
        Action::HandleAlert(AlertResponse::Tap("Delete".to_owned()))
    );
    // And each action keeps its arguments
    assert_arguments(&flow);
}

fn assert_arguments(flow: &Flow) {
    let Action::AssertText(total) = &flow.step("total").unwrap().action else {
        panic!("total isn't assertText");
    };
    assert_eq!(
        total.expected,
        TextMatch::Matches(r"^\$\d+\.\d{2}$".to_owned())
    );
    let Action::ScrollUntilVisible(scroll) = &flow.step("scroll").unwrap().action else {
        panic!("scroll isn't scrollUntilVisible");
    };
    assert_eq!(scroll.direction, Direction::Up);
    assert_eq!(scroll.max_scrolls, 30);
    let relations: Vec<Relation> = scroll.target.selector.relations.keys().copied().collect();
    assert_eq!(relations, [Relation::ChildOf]);
    assert_eq!(scroll.target.selector.grade(), Grade::C);
    assert_eq!(
        flow.step("login").unwrap().note.as_deref(),
        Some("plain note, with a comma")
    );
}

/// A valid one-step flow, with `top` on line 5, `extra` on line 9 (inside step s1, before its
/// action), `selector` as s1's selector and `step2` as a second step.
fn minimal(top: &str, selector: &str, extra: &str, step2: &str) -> String {
    let extra = if extra.is_empty() {
        String::new()
    } else {
        format!("{extra}\n    ")
    };
    format!(
        "crampet: 0\nid: auth.login\nname: Name\nintent: Intent\n{top}\nsteps:\n  - id: s1\n    \
         intent: Tap it\n    {extra}tapOn: {{ selector: {selector} }}\n  {step2}"
    )
}

const SELECTOR: &str = "{ id: \"welcome.signIn\" }";

fn with_top(top: &str) -> String {
    minimal(top, SELECTOR, "", "")
}

fn with_selector(selector: &str) -> String {
    minimal("", selector, "", "")
}

fn with_extra(extra: &str) -> String {
    minimal("", SELECTOR, extra, "")
}

#[test]
fn an_invalid_flow_is_refused_naming_the_place() {
    // Given a flow per rule
    let cases: Vec<(String, &str)> = vec![
        // Strictness (D17)
        (
            "crampet: 1\nid: a\nname: n\nintent: i\nsteps: []".to_owned(),
            "flow:1:10: This Crampet reads flow format 0, not 1",
        ),
        (
            with_extra("timeoutMS: 5"),
            "flow:9:5: step s1: Unknown key `timeoutMS` in a step",
        ),
        (
            with_extra("longPressOn: {}"),
            "flow:9:5: step s1: `longPressOn` isn't supported yet",
        ),
        (with_top("meta: {}"), "flow:5:1: `meta` isn't supported yet"),
        (
            with_top("preconditions: { systemPrompts: hide }"),
            "`hide` isn't a systemPrompts setting",
        ),
        (
            with_selector("{ id: \"x\" }, ios: { id: \"y\" }"),
            "step s1: `ios` isn't supported yet",
        ),
        (
            with_extra("hideKeyboard: {}"),
            "step s1: The step has 2 actions (`tapOn`, `hideKeyboard`)",
        ),
        (
            with_top("id: again"),
            "`id` appears twice in the same mapping",
        ),
        (
            with_selector("{ role: buton }"),
            "flow:9:32: step s1: `buton` isn't a role",
        ),
        (
            with_extra("optional: yes"),
            "step s1: Expected `true` or `false`, found `yes`",
        ),
        (
            with_selector("\"welcome\""),
            "step s1: Expected a mapping for a selector, found text",
        ),
        (
            with_selector("~"),
            "step s1: Expected a mapping for a selector, found nothing",
        ),
        // Invariants
        (
            with_selector("{}"),
            "step s1: A selector needs at least one key",
        ),
        (
            with_selector("{ point: { x: 0.5, y: 2 } }"),
            "`point` is normalised",
        ),
        (
            with_selector("{ id: \"a\", point: { x: 0.5, y: 0.5 } }"),
            "A `point` selector can't have other keys",
        ),
        (
            with_selector("{ label: \"${secrets.PIN}\" }"),
            "A selector can't use ${secrets.…}",
        ),
        (
            with_selector("{ label: \"${env.PIN}\" }"),
            "`${env.PIN}` isn't a variable",
        ),
        (
            with_selector("{ text: { matches: \"(\" } }"),
            "isn't a valid regular expression",
        ),
        (
            with_selector("{ text: { contains: \"a\", matches: \"b\" } }"),
            "a text match needs exactly one of",
        ),
        (
            with_extra("locked: true\n    optional: true"),
            "step s1: A locked step can't be optional",
        ),
        (
            with_extra("timeoutMs: 0"),
            "step s1: `timeoutMs` must be more than 0",
        ),
        (
            minimal(
                "",
                SELECTOR,
                "",
                "- id: s1\n    intent: again\n    hideKeyboard: {}",
            ),
            "Two steps have the id `s1`",
        ),
        (
            with_selector("{ id: \"x\" }").replace("tapOn:", "optional: true\n    assertVisible:"),
            "step s1: An assertion can't be optional: it would never fail",
        ),
        (with_top("tags: [a, a]"), "`a` is in `tags` twice"),
        (
            with_top("name: \"\"").replace("name: Name\n", ""),
            "A flow needs a `name`",
        ),
    ];
    for (yaml, message) in cases {
        // When it's read
        let error = Flow::parse(&yaml, None)
            .expect_err(&format!("Read an invalid flow; expected: {message}"));

        // Then the refusal names the rule and the place
        assert_eq!(error.code, Code::FlowInvalid);
        assert!(
            error.message.contains(message),
            "{:?} doesn't contain {message:?}",
            error.message
        );
    }
}

#[test]
fn lookahead_and_backreferences_are_valid_patterns() {
    // Given patterns Swift's `Regex` takes (D79)
    for pattern in [
        r"(?=.*\d)\w+",
        r"(?!Error).*",
        r"(\w+) \1",
        r"(?<word>\w+) \k<word>",
        // Not lookbehind: an escaped parenthesis, a character class and a comment.
        r"\(?<=a",
        r"[(?<=]+",
        r"a(?#(?<=)b",
    ] {
        // When one is read
        let yaml = pattern.replace('\\', "\\\\");
        let flow = Flow::parse(
            &with_selector(&format!("{{ text: {{ matches: \"{yaml}\" }} }}")),
            None,
        );

        // Then it's accepted
        assert!(flow.is_ok(), "{pattern}: {flow:?}");
        assert!(TextMatch::matching(pattern).is_ok(), "{pattern}");
    }
}

#[test]
fn lookbehind_is_an_invalid_pattern() {
    // Given lookbehinds, which Swift 6.4's `Regex` refuses (D79)
    for pattern in [
        r"(?<=\$)\d+",
        r"(?<!un)read",
        r"(?:x|(?<=y))z",
        // The backslash is escaped, not the parenthesis.
        r"\\(?<=a)",
    ] {
        // When one is read
        let yaml = pattern.replace('\\', "\\\\");
        let error = Flow::parse(
            &with_selector(&format!("{{ text: {{ matches: \"{yaml}\" }} }}")),
            None,
        )
        .expect_err(pattern);

        // Then it's refused as any invalid pattern
        assert_eq!(error.code, Code::FlowInvalid);
        assert!(
            error.message.contains(&format!(
                "`{pattern}` isn't a valid regular expression: lookbehind is not currently \
                 supported"
            )),
            "{}",
            error.message
        );
    }
}

#[test]
fn a_refusal_starts_with_the_source_file() {
    // When a named file doesn't read
    let error = Flow::parse(&with_extra("nope: 1"), Some("auth/login.flow.yaml")).unwrap_err();

    // Then the message starts with its name, line and column
    assert!(
        error
            .message
            .starts_with("auth/login.flow.yaml:9:5: step s1:"),
        "{}",
        error.message
    );
}
