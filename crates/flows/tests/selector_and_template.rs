//! Ported from `SelectorAndTemplateTests` (`ElementSelectorGradeTests`, `TemplateTests`,
//! `FlowVariableNamesTests`).

#![allow(clippy::too_many_lines)] // Ported Swift tests keep their cases in one place.

mod support;

use std::collections::BTreeMap;

use crampet_flows::{
    Action, Flow, Grade, Part, Relation, SelectorKeys, Step, StepId, Target, Template, TextMatch,
    Variable,
};
use crampet_primitives::{Point, Role};
use support::{by_id, equals, selector};

// ElementSelectorGradeTests

#[test]
fn grades_follow_the_format() {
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
    for (selector, grade) in cases {
        assert_eq!(selector.grade(), grade, "{selector}");
    }
    assert!(Grade::A < Grade::B && Grade::D < Grade::F);
}

#[test]
fn a_flows_weakest_grade_is_its_worst_steps() {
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

#[test]
fn only_actions_on_an_element_have_a_target() {
    let selector_ = by_id("go");
    let target = Target::with_fallbacks(
        selector_.clone(),
        vec![selector(SelectorKeys {
            label: Some(equals("Go")),
            ..SelectorKeys::default()
        })],
    );

    let tap = Action::TapOn(target.clone());
    assert_eq!(tap.target(), Some(&target));
    assert_eq!(tap.selector(), Some(&selector_));
    let assert_visible = Action::AssertVisible(selector_.clone());
    assert_eq!(assert_visible.target(), None);
    assert_eq!(assert_visible.selector(), Some(&selector_));
    assert_eq!(Action::HideKeyboard.selector(), None);
}

// TemplateTests

fn literal(text: &str) -> Part {
    Part::Literal(text.to_owned())
}

#[test]
fn parses() {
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
        let template = Template::new(string).unwrap();
        assert_eq!(template.parts, parts, "{string}");
        assert_eq!(
            Template::new(&template.to_string()).unwrap(),
            template,
            "{template}"
        );
    }
}

#[test]
fn writes_escapes_only_where_needed() {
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
fn refuses() {
    for string in [
        "${vars}",
        "${vars.}",
        "${vars.1X}",
        "${env.X}",
        "${run}",
        "${vars.X",
        "${}",
    ] {
        assert!(Template::new(string).is_err(), "{string}");
    }
}

#[test]
fn resolves() {
    let template = Template::new("qa+${run.id}@${vars.DOMAIN}").unwrap();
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
    assert_eq!(resolved, Ok("qa+42@example.com".to_owned()));
    assert!(!template.contains_secret());
    assert!(Template::new("${secrets.X}").unwrap().contains_secret());
}

// FlowVariableNamesTests

#[test]
fn a_flow_names_the_variables_its_own_steps_use() {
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

    assert_eq!(flow.value_names(), ["API_HOST", "EMAIL"]);
    assert_eq!(flow.secret_names(), ["PASSWORD"]);
}
