//! What the ported Swift test target shares: the fixture's flows and short ways to build values.

#![allow(clippy::too_many_lines, reason = "a test keeps its cases in one place")]
#![allow(dead_code, reason = "each test binary uses some of the support")]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crampet_flows::{
    Action, AlertResponse, AppLaunch, AssertText, Direction, ElementSelector, Flow, InputText,
    Mode, Preconditions, Relation, RunFlow, ScrollUntilVisible, SelectorKeys, Step, StepId,
    SystemPrompts, Target, Template, TextMatch, WaitFor, WaitState,
};
use crampet_primitives::{FlowId, Permission, Point, Role, permission};

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The file as committed: a checkout with `core.autocrlf` adds CRs, the canonical form has none.
pub fn read_lf(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    String::from_utf8(bytes).unwrap().replace("\r\n", "\n")
}

/// The fixture's first flow: spike S5's journey (docs/04-flow-format.md, M1's runner target).
pub fn sign_in_text() -> String {
    read_lf(
        &repo_root()
            .join("fixtures/sample-ios-app/.crampet/flows/auth/sign-in-open-settings.flow.yaml"),
    )
}

pub fn sign_in() -> Flow {
    Flow::parse(&sign_in_text(), None).unwrap()
}

pub fn equals(text: &str) -> TextMatch {
    TextMatch::Equals(Template::literal(text))
}

pub fn selector(keys: SelectorKeys) -> ElementSelector {
    ElementSelector::new(keys).unwrap()
}

pub fn by_id(id: &str) -> ElementSelector {
    selector(SelectorKeys {
        identifier: Some(equals(id)),
        ..SelectorKeys::default()
    })
}

fn template(text: &str) -> Template {
    Template::new(text).unwrap()
}

fn step(id: &str, intent: &str, action: Action) -> Step {
    Step::new(id, intent, action).unwrap()
}

/// The flow of `FlowWritingTests.roundTripsEveryCoreAction`; `tests/golden/` keeps Swift's
/// text of it (with one more step).
pub fn every_core_action() -> Flow {
    let launch = AppLaunch::new(
        true,
        vec![template("-crampetTestMode")],
        BTreeMap::from([
            ("TOKEN".to_owned(), template("${secrets.TOKEN}")),
            ("A".to_owned(), Template::literal("1")),
        ]),
    )
    .unwrap();
    let steps = vec![
        step(
            "s1",
            "Find the card",
            Action::ScrollUntilVisible(
                ScrollUntilVisible::new(
                    Target::new(selector(SelectorKeys {
                        role: Some(Role::Cell),
                        index: Some(2),
                        relations: BTreeMap::from([
                            (
                                Relation::Below,
                                selector(SelectorKeys {
                                    text: Some(TextMatch::Contains(Template::literal("Cards"))),
                                    ..SelectorKeys::default()
                                }),
                            ),
                            (Relation::ChildOf, by_id("pay.list")),
                        ]),
                        ..SelectorKeys::default()
                    })),
                    Direction::Left,
                    3,
                )
                .unwrap(),
            ),
        ),
        Step::with(
            StepId::from("s2"),
            "Tap it".to_owned(),
            Action::TapOn(Target::new(selector(SelectorKeys {
                point: Some(Point::new(0.5, 0.82)),
                ..SelectorKeys::default()
            }))),
            true,
            Some(Duration::from_millis(1500)),
            false,
            Some("Line one\nline \"two\"".to_owned()),
        )
        .unwrap(),
        step(
            "s3",
            "Type the price",
            Action::InputText(InputText::new(
                None,
                template("$4.99 and $${literal}"),
                Mode::Append,
            )),
        ),
        step("s4", "Close the keyboard", Action::HideKeyboard),
        step(
            "s5",
            "Wait",
            Action::WaitFor(WaitFor::new(
                selector(SelectorKeys {
                    role: Some(Role::Indicator),
                    ..SelectorKeys::default()
                }),
                WaitState::Absent,
            )),
        ),
        Step::with(
            StepId::from("s6"),
            "Total".to_owned(),
            Action::AssertText(
                AssertText::new(
                    selector(SelectorKeys {
                        value: Some(TextMatch::Matches("x".to_owned())),
                        ..SelectorKeys::default()
                    }),
                    TextMatch::matching(r"^\$\d+$").unwrap(),
                )
                .unwrap(),
            ),
            false,
            None,
            true,
            None,
        )
        .unwrap(),
        step("s7", "Accept", Action::HandleAlert(AlertResponse::Accept)),
        step("s8", "Dismiss", Action::HandleAlert(AlertResponse::Dismiss)),
        step(
            "s9",
            "Delete",
            Action::HandleAlert(AlertResponse::Tap("Delete".to_owned())),
        ),
        step(
            "s10",
            "Sign in",
            Action::RunFlow(
                RunFlow::new(
                    FlowId::new("auth.login"),
                    BTreeMap::from([("USER".to_owned(), template("qa+${run.id}"))]),
                )
                .unwrap(),
            ),
        ),
        step("s11", "Relaunch", Action::LaunchApp(AppLaunch::default())),
        step(
            "s12",
            "Gone",
            Action::AssertNotVisible(selector(SelectorKeys {
                label: Some(equals("on")),
                ..SelectorKeys::default()
            })),
        ),
    ];
    Flow::with(
        FlowId::new("pay.card"),
        "yes".to_owned(),
        "Pay: then check".to_owned(),
        vec!["smoke".to_owned(), "has,comma".to_owned()],
        vec!["staging".to_owned()],
        Preconditions {
            launch_app: Some(launch),
            permissions: [
                (Permission::Photos, permission::State::NotDetermined),
                (Permission::Camera, permission::State::Granted),
            ]
            .into(),
            system_prompts: Some(SystemPrompts::Show),
        },
        steps,
    )
    .unwrap()
}
