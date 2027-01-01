//! Selector grades, templates and the variables a flow names.

#![allow(clippy::too_many_lines, reason = "a test keeps its cases in one place")]

use crate::support;

use std::collections::BTreeMap;

use crampet_flows::{
    Action, Flow, Grade, Part, Relation, SelectorKeys, Step, StepId, Target, Template, TextMatch,
    Variable,
};
use crampet_primitives::{Point, Role};
use support::{by_id, equals, selector};

#[test]
fn each_selector_gets_the_formats_grade() {
    // Given a selector of each shape
    let child = || BTreeMap::from([(Relation::ChildOf, by_id("list"))]);
    let keys = SelectorKeys::default;
    let cases = [
        (by_id("a"), Grade::A),
        (
            selector(SelectorKeys {
                identifier: Some(equals("a")),
                role: Some(Role::Button),
                ..keys()
            }),
            Grade::A,
        ),
        (
            selector(SelectorKeys {
                role: Some(Role::Button),
                label: Some(equals("Continue")),
                ..keys()
            }),
            Grade::B,
        ),
        (
            selector(SelectorKeys {
                role: Some(Role::Cell),
                text: Some(equals("Row")),
                ..keys()
            }),
            Grade::B,
        ),
        (
            selector(SelectorKeys {
                label: Some(equals("Continue")),
                ..keys()
            }),
            Grade::C,
        ),
        (
            selector(SelectorKeys {
                text: Some(equals("Row")),
                relations: child(),
                ..keys()
            }),
            Grade::C,
        ),
        (
            selector(SelectorKeys {
                value: Some(equals("On")),
                ..keys()
            }),
            Grade::C,
        ),
        (
            selector(SelectorKeys {
                role: Some(Role::Cell),
                index: Some(2),
                relations: child(),
                ..keys()
            }),
            Grade::D,
        ),
        (
            selector(SelectorKeys {
                role: Some(Role::Button),
                ..keys()
            }),
            Grade::D,
        ),
        (
            selector(SelectorKeys {
                identifier: Some(equals("a")),
                index: Some(1),
                ..keys()
            }),
            Grade::D,
        ),
        (
            selector(SelectorKeys {
                point: Some(Point::new(0.1, 0.9)),
                ..keys()
            }),
            Grade::F,
        ),
        // contains/matches lower the grade by one (D16)
        (
            selector(SelectorKeys {
                identifier: Some(TextMatch::Contains(Template::literal("suc."))),
                ..keys()
            }),
            Grade::B,
        ),
        (
            selector(SelectorKeys {
                role: Some(Role::StaticText),
                text: Some(TextMatch::matching(r"^Card \d+$").unwrap()),
                ..keys()
            }),
            Grade::C,
        ),
        (
            selector(SelectorKeys {
                label: Some(TextMatch::Contains(Template::literal("card"))),
                ..keys()
            }),
            Grade::D,
        ),
        (
            selector(SelectorKeys {
                label: Some(TextMatch::Contains(Template::literal("card"))),
                index: Some(0),
                ..keys()
            }),
            Grade::F,
        ),
    ];

    // When graded; Then the format's grade comes out
    for (selector, grade) in cases {
        assert_eq!(selector.grade(), grade, "{selector}");
    }

    // And a worse grade sorts higher
    assert!(Grade::A < Grade::B && Grade::D < Grade::F);
}

#[test]
fn a_flows_weakest_grade_is_its_worst_steps() {
    // Given flows of selectors, each ending with a step that has none
    let flow = |selectors: Vec<crampet_flows::ElementSelector>| {
        let mut steps: Vec<Step> = selectors
            .into_iter()
            .enumerate()
            .map(|(index, selector)| {
                Step::new(
                    StepId(format!("s{index}")),
                    "Tap",
                    Action::TapOn(Target::new(selector)),
                )
                .unwrap()
            })
            .collect();
        steps.push(Step::new("end", "Hide", Action::HideKeyboard).unwrap());
        Flow::new("a.b", "Name", "Intent", steps).unwrap()
    };
    let by_label = || {
        selector(SelectorKeys {
            label: Some(equals("Go")),
            ..SelectorKeys::default()
        })
    };

    // When / Then the worst selector's grade is the flow's
    assert_eq!(
        flow(vec![by_id("go"), by_label()]).weakest_selector_grade(),
        Some(Grade::C)
    );
    assert_eq!(
        flow(vec![by_id("go")]).weakest_selector_grade(),
        Some(Grade::A)
    );
    assert_eq!(flow(vec![]).weakest_selector_grade(), None);
}

fn literal(text: &str) -> Part {
    Part::Literal(text.to_owned())
}

#[test]
fn a_template_parses_into_parts_and_reads_back() {
    // Given text with variables and escapes
    let cases: Vec<(&str, Vec<Part>)> = vec![
        ("plain", vec![literal("plain")]),
        ("", vec![]),
        (
            "${vars.EMAIL}",
            vec![Part::Variable(Variable::Value("EMAIL".to_owned()))],
        ),
        (
            "test+${run.id}@example.com",
            vec![
                literal("test+"),
                Part::Variable(Variable::RunId),
                literal("@example.com"),
            ],
        ),
        (
            "${run.timestamp}${platform}",
            vec![
                Part::Variable(Variable::RunTimestamp),
                Part::Variable(Variable::Platform),
            ],
        ),
        (
            "${secrets.PIN}",
            vec![Part::Variable(Variable::Secret("PIN".to_owned()))],
        ),
        ("$4.99", vec![literal("$4.99")]),
        ("$$", vec![literal("$")]),
        ("$${vars.X}", vec![literal("${vars.X}")]),
        ("cost: $", vec![literal("cost: $")]),
        (
            "$$${vars.X}",
            vec![
                literal("$"),
                Part::Variable(Variable::Value("X".to_owned())),
            ],
        ),
    ];
    for (string, parts) in cases {
        // When parsed
        let template = Template::new(string).unwrap();

        // Then the parts are right, and its text parses the same
        assert_eq!(template.parts, parts, "{string}");
        assert_eq!(
            Template::new(&template.to_string()).unwrap(),
            template,
            "{template}"
        );
    }
}

#[test]
fn a_dollar_is_escaped_only_where_needed() {
    // When / Then only what would read as a variable is escaped
    assert_eq!(Template::new("$4.99").unwrap().to_string(), "$4.99");
    assert_eq!(
        Template::new("$$${vars.X}").unwrap().to_string(),
        "$$${vars.X}"
    );
    assert_eq!(
        Template::literal("${not a var}").to_string(),
        "$${not a var}"
    );
    assert_eq!(Template::literal("$$").to_string(), "$$$");
    assert_eq!(Template::new("$$$").unwrap(), Template::literal("$$"));
}

#[test]
fn a_malformed_or_unknown_variable_is_refused() {
    // Given a broken or unknown variable
    for string in [
        "${vars}",
        "${vars.}",
        "${vars.1X}",
        "${env.X}",
        "${run}",
        "${vars.X",
        "${}",
    ] {
        // When / Then it doesn't parse
        assert!(Template::new(string).is_err(), "{string}");
    }
}

#[test]
fn a_template_resolves_each_variable() {
    // Given two variables and no secret
    let template = Template::new("qa+${run.id}@${vars.DOMAIN}").unwrap();

    // When resolved
    let resolved = template.resolved(|variable| {
        Ok::<_, ()>(
            match variable {
                Variable::RunId => "42",
                Variable::Value(name) if name == "DOMAIN" => "example.com",
                _ => "?",
            }
            .to_owned(),
        )
    });

    // Then each is replaced
    assert_eq!(resolved, Ok("qa+42@example.com".to_owned()));

    // And only a secret reference counts as one
    assert!(!template.contains_secret());
    assert!(Template::new("${secrets.X}").unwrap().contains_secret());
}

#[test]
fn a_flow_names_each_variable_and_secret_once() {
    // Given a flow using a variable twice, a secret and a run id
    let flow = Flow::parse(
        r#"crampet: 0
id: auth.sign-in
name: Sign in
intent: Sign in
preconditions:
  launchApp:
    arguments: ["-host", "${vars.API_HOST}"]
steps:
  - id: s1
    intent: Email
    inputText:
      selector: { id: "email" }
      text: "${vars.EMAIL}"
  - id: s2
    intent: Password
    inputText:
      selector: { id: "password" }
      text: "${secrets.PASSWORD}"
  - id: s3
    intent: Email again
    inputText:
      selector: { id: "email" }
      text: "${vars.EMAIL} at ${run.id}"
"#,
        None,
    )
    .unwrap();

    // When / Then each name is listed once, secrets apart
    assert_eq!(flow.value_names(), ["API_HOST", "EMAIL"]);
    assert_eq!(flow.secret_names(), ["PASSWORD"]);
}
