//! Ported from `SynthesizerTests`. Golden tests: a fixed trace becomes this flow file, with no
//! model involved (boundary 4).

mod support;

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use crampet_authoring::Plan;
use crampet_authoring::plan::Question;
use crampet_authoring::synthesizer::{Header, Synthesizer};
use crampet_device::trace::{
    self, Check, Entry, Finish, Kind, Outcome, ProposedAssertion, WaitState,
};
use crampet_device::{InteractionTrace, ScrollDirection, Snapshot};
use crampet_flows::{Action, AlertResponse, AppLaunch, Flow, Template};
use crampet_primitives::error::Code;
use crampet_primitives::{CrampetError, FlowId, Role};
use support::{N, act, bare, on, screen, screen_with, steps, target};

fn header() -> Header {
    Header {
        id: FlowId::new("auth.sign-in-open-settings"),
        name: "Sign in and open Settings".to_owned(),
        intent: "Sign in with the test user, then open the Settings tab".to_owned(),
        launch: Some(
            AppLaunch::new(
                true,
                vec![Template::literal("-crampetTestMode")],
                std::collections::BTreeMap::new(),
            )
            .unwrap(),
        ),
    }
}

fn plan(intents: &[&str]) -> Plan {
    Plan::new(intents).unwrap()
}

fn draft(plan: &Plan, entries: Vec<Entry>) -> Result<Flow, CrampetError> {
    draft_with(plan, entries, &HashMap::new())
}

fn draft_with(
    plan: &Plan,
    entries: Vec<Entry>,
    variables: &HashMap<String, String>,
) -> Result<Flow, CrampetError> {
    Synthesizer::default().draft(&header(), plan, &InteractionTrace::new(entries), variables)
}

fn boundary(intent: &str) -> Entry {
    Entry::StepBoundary {
        at: SystemTime::now(),
        intent: intent.to_owned(),
        assertions: Vec::new(),
    }
}

fn finish(summary: &str, assertions: Vec<ProposedAssertion>) -> Entry {
    Entry::Finish(Finish {
        at: SystemTime::now(),
        summary: summary.to_owned(),
        assertions,
    })
}

fn assertion(intent: &str, check: Check, screen: &Snapshot, r#ref: &str) -> ProposedAssertion {
    ProposedAssertion {
        intent: intent.to_owned(),
        check,
        target: target(screen, r#ref),
    }
}

fn text(equals: &str) -> Check {
    Check::Text {
        equals: equals.to_owned(),
    }
}

fn wait(state: WaitState, text: Option<&str>, waited: Duration) -> Kind {
    Kind::WaitFor {
        state,
        text: text.map(str::to_owned),
        waited,
    }
}

fn intents(flow: &Flow) -> Vec<&str> {
    flow.steps.iter().map(|step| step.intent.as_str()).collect()
}

#[expect(
    clippy::too_many_lines,
    reason = "the trace and the whole flow file it becomes, side by side"
)]
#[test]
fn signs_in_and_opens_settings() {
    let welcome = screen(vec![
        N::new(Role::StaticText).text("Welcome"),
        N::new(Role::Button).id("welcome.signIn").label("Sign in"),
    ]);
    let sign_in = screen(vec![
        N::new(Role::TextField).id("signIn.email").label("Email"),
        N::new(Role::SecureTextField)
            .id("signIn.password")
            .label("Password"),
        N::new(Role::Button).label("Continue"),
    ]);
    let home = screen(vec![
        N::new(Role::StaticText)
            .id("home.greeting")
            .text("Hello, Ada"),
        N::new(Role::TabBar).children(vec![
            N::new(Role::Tab).id("house").label("Home"),
            N::new(Role::Tab).label("Settings"),
        ]),
    ]);
    let settings = screen(vec![
        N::new(Role::StaticText)
            .id("settings.email")
            .text("ada@example.com"),
        N::new(Role::Button)
            .id("settings.signOut")
            .label("Sign out"),
    ]);

    let entries = vec![
        on(Kind::Tap, &welcome, "e3"),
        boundary("Open the sign-in screen"),
        Entry::Note {
            at: SystemTime::now(),
            text: "On the sign-in screen".to_owned(),
        },
        // A refused tap is not part of the journey.
        act(
            Kind::Tap,
            Some((&welcome, "e3")),
            Outcome::Failed {
                message: "stale ref e3".to_owned(),
            },
        ),
        on(
            Kind::Fill {
                text: "ada@example.com".to_owned(),
            },
            &sign_in,
            "e2",
        ),
        on(
            Kind::FillSecret {
                name: "TEST_USER_PASSWORD".to_owned(),
            },
            &sign_in,
            "e3",
        ),
        boundary("Enter the test user's credentials"),
        act(Kind::HideKeyboard, None, Outcome::Unchanged),
        on(Kind::Tap, &sign_in, "e4"),
        boundary("Submit the sign-in form"),
        Entry::User {
            at: SystemTime::now(),
            text: "Looks right".to_owned(),
        },
        on(
            wait(WaitState::Visible, Some("Settings"), Duration::from_secs(7)),
            &home,
            "e5",
        ),
        on(Kind::Tap, &home, "e5"),
        boundary("Open the Settings tab"),
        finish(
            "Signed in and opened Settings",
            vec![
                assertion(
                    "Settings shows the user's email",
                    text("ada@example.com"),
                    &settings,
                    "e2",
                ),
                assertion(
                    "Settings offers to sign out",
                    Check::Visible,
                    &settings,
                    "e3",
                ),
            ],
        ),
    ];
    let plan = Plan::with(
        vec!["Sign in".to_owned(), "Open Settings".to_owned()],
        Vec::new(),
        vec!["TEST_USER_EMAIL".to_owned()],
        vec!["TEST_USER_PASSWORD".to_owned()],
        Vec::<Question>::new(),
    )
    .unwrap();
    let flow = draft_with(
        &plan,
        entries,
        &HashMap::from([
            ("TEST_USER_EMAIL".to_owned(), "ada@example.com".to_owned()),
            ("UNUSED".to_owned(), "Ada".to_owned()),
        ]),
    )
    .unwrap();

    assert_eq!(
        flow.yaml(),
        r#"crampet: 0
id: auth.sign-in-open-settings
name: Sign in and open Settings
intent: Sign in with the test user, then open the Settings tab
preconditions:
  launchApp:
    clearState: true
    arguments: ["-crampetTestMode"]
steps:
  - id: s1
    intent: Open the sign-in screen
    tapOn:
      selector: { id: "welcome.signIn" }
      fallbacks: [{ role: button, label: "Sign in" }]
  - id: s2
    intent: "Enter the test user's credentials: type into “Email”"
    inputText:
      selector: { id: "signIn.email" }
      fallbacks: [{ role: textField, label: "Email" }]
      text: "${vars.TEST_USER_EMAIL}"
  - id: s3
    intent: "Enter the test user's credentials: type into “Password”"
    inputText:
      selector: { id: "signIn.password" }
      fallbacks: [{ role: secureTextField, label: "Password" }]
      text: "${secrets.TEST_USER_PASSWORD}"
  - id: s4
    intent: Submit the sign-in form
    tapOn:
      selector: { role: button, label: "Continue" }
  - id: s5
    intent: Open the Settings tab
    tapOn:
      selector: { role: tab, label: "Settings" }
    timeoutMs: 14000
  - id: s6
    intent: Settings shows the user's email
    assertText:
      selector: { id: "settings.email" }
      equals: "${vars.TEST_USER_EMAIL}"
  - id: s7
    intent: Settings offers to sign out
    assertVisible:
      selector: { id: "settings.signOut" }
"#
    );
    // A draft is a flow file the strict reader takes as it is.
    assert_eq!(Flow::parse(&flow.yaml(), None).unwrap(), flow);
}

#[test]
fn reuses_flows_and_relaunches_with_the_same_arguments() {
    let list = screen(vec![N::new(Role::Button).label("Add card")]);
    let entries = vec![
        bare(Kind::Relaunch { clear_state: true }),
        on(Kind::Tap, &list, "e2"),
    ];
    let plan = Plan::with(
        vec!["Add a card".to_owned()],
        vec![FlowId::new("auth.login")],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    let flow = draft(&plan, entries).unwrap();

    assert_eq!(
        steps(&flow.yaml()),
        r#"steps:
  - id: s1
    intent: Run auth.login
    runFlow:
      ref: auth.login
  - id: s2
    intent: Relaunch the app with no data
    launchApp:
      clearState: true
      arguments: ["-crampetTestMode"]
  - id: s3
    intent: "Tap “Add card”"
    tapOn:
      selector: { role: button, label: "Add card" }
"#
    );
}

/// id → role and label → the same inside an ancestor → index → point (docs/06-agents.md §1).
#[test]
fn picks_the_best_selector_that_finds_the_element_alone() {
    let screen = screen(vec![
        N::new(Role::Cell)
            .id("card.visa")
            .children(vec![N::new(Role::Button).id("card.delete").label("Delete")]),
        N::new(Role::Cell)
            .label("Mastercard")
            .children(vec![N::new(Role::Button).id("card.delete").label("Delete")]),
        N::new(Role::Button).frame(300.0, 40.0, 40.0, 40.0),
        N::new(Role::Button).frame(340.0, 40.0, 40.0, 40.0),
        N::new(Role::Image).frame(0.0, 600.0, 400.0, 200.0),
    ]);
    let entries = vec![
        on(Kind::Tap, &screen, "e3"),
        on(Kind::Tap, &screen, "e5"),
        on(Kind::Tap, &screen, "e7"),
        on(Kind::Tap, &screen, "e8"),
    ];
    let flow = draft(&plan(&["Delete cards"]), entries).unwrap();

    assert_eq!(
        steps(&flow.yaml()),
        r#"steps:
  - id: s1
    intent: "Tap “Delete”"
    tapOn:
      selector: { id: "card.delete", childOf: { id: "card.visa" } }
      fallbacks: [{ role: button, label: "Delete", childOf: { id: "card.visa" } }]
  - id: s2
    intent: "Tap “Delete”"
    tapOn:
      selector: { id: "card.delete", childOf: { role: cell, label: "Mastercard" } }
      fallbacks: [{ role: button, label: "Delete", childOf: { role: cell, label: "Mastercard" } }]
  - id: s3
    intent: Tap the button
    tapOn:
      selector: { role: button, index: 3 }
    note: "Grade D selector: by position, nothing names this element alone"
  - id: s4
    intent: Tap the image
    tapOn:
      selector: { role: image }
    note: "Grade D selector: by position, nothing names this element alone"
"#
    );
}

#[test]
fn waits_implicitly_and_only_writes_a_wait_no_action_follows() {
    let loading = screen(vec![
        N::new(Role::Indicator).id("loading").label("Loading"),
        N::new(Role::Button).label("Retry"),
    ]);
    let loaded = screen(vec![
        N::new(Role::StaticText).id("list.title").text("Cards"),
    ]);
    let entries = vec![
        // Gone after 1 s: a wait, with the default timeout.
        on(
            wait(WaitState::Gone, None, Duration::from_secs(1)),
            &loading,
            "e2",
        ),
        // Shown after 9 s and not acted on: a wait, twice as long, in whole seconds.
        on(
            wait(
                WaitState::Visible,
                Some("Cards"),
                Duration::from_millis(9_200),
            ),
            &loaded,
            "e2",
        ),
        // Text that never showed: nothing to write.
        act(
            wait(WaitState::Visible, Some("Nope"), Duration::from_secs(30)),
            None,
            Outcome::TimedOut,
        ),
        // Text with no element, which only its absence can say.
        bare(wait(WaitState::Gone, Some("Spinner"), Duration::ZERO)),
    ];
    let flow = draft(&plan(&["Wait"]), entries).unwrap();

    assert_eq!(
        steps(&flow.yaml()),
        r#"steps:
  - id: s1
    intent: "Wait for “Loading” to go"
    waitFor:
      selector: { id: "loading" }
      state: absent
  - id: s2
    intent: "Wait for “Cards”"
    waitFor:
      selector: { id: "list.title" }
    timeoutMs: 19000
  - id: s3
    intent: "Wait for “Spinner” to go"
    waitFor:
      selector: { text: "Spinner" }
      state: absent
"#
    );
}

#[test]
fn scrolls_to_the_next_element_it_acts_on() {
    let list = screen(vec![N::new(Role::ScrollView).children(vec![
        N::new(Role::Cell).id("row.single-use").label("Single-use card"),
    ])]);
    let down = || Kind::Scroll {
        direction: ScrollDirection::Down,
    };
    let entries = vec![
        on(down(), &list, "e2"),
        act(down(), None, Outcome::Unchanged),
        bare(down()),
        on(Kind::Tap, &list, "e3"),
        boundary("Open the single-use card"),
        // The keyboard wasn't up and the content ended: no steps.
        act(Kind::HideKeyboard, None, Outcome::Unchanged),
        act(
            Kind::Scroll {
                direction: ScrollDirection::Up,
            },
            None,
            Outcome::Unchanged,
        ),
    ];
    let flow = draft(&plan(&["Open the single-use card"]), entries).unwrap();

    assert_eq!(
        steps(&flow.yaml()),
        r#"steps:
  - id: s1
    intent: "Open the single-use card: scroll to “Single-use card”"
    scrollUntilVisible:
      selector: { id: "row.single-use" }
      fallbacks: [{ role: cell, label: "Single-use card" }]
  - id: s2
    intent: "Open the single-use card: tap “Single-use card”"
    tapOn:
      selector: { id: "row.single-use" }
      fallbacks: [{ role: cell, label: "Single-use card" }]
"#
    );
}

#[test]
fn answers_alerts_that_are_part_of_the_journey() {
    let entries = vec![
        bare(Kind::HandleAlert {
            response: trace::AlertResponse::Tap {
                button: "Delete".to_owned(),
            },
        }),
        bare(Kind::HandleAlert {
            response: trace::AlertResponse::Accept,
        }),
    ];
    let flow = draft(&plan(&["Confirm"]), entries).unwrap();
    let actions: Vec<&Action> = flow.steps.iter().map(|step| &step.action).collect();
    assert_eq!(
        actions,
        [
            &Action::HandleAlert(AlertResponse::Tap("Delete".to_owned())),
            &Action::HandleAlert(AlertResponse::Accept),
        ]
    );
}

#[test]
fn takes_the_last_finish_after_a_rejected_recording() {
    let screen = screen(vec![N::new(Role::StaticText).id("done").text("Done")]);
    let entries = vec![
        on(Kind::Tap, &screen, "e2"),
        finish(
            "First",
            vec![assertion("Shows Done", Check::Visible, &screen, "e2")],
        ),
        Entry::User {
            at: SystemTime::now(),
            text: "Check the text instead".to_owned(),
        },
        finish(
            "Second",
            vec![assertion("Says Done", text("Done"), &screen, "e2")],
        ),
    ];
    let flow = draft(&plan(&["Finish"]), entries).unwrap();
    assert_eq!(intents(&flow), ["Tap “Done”", "Says Done"]);
}

#[test]
fn refuses_what_flows_cant_say() {
    for (kind, code) in [
        (Kind::LongPress, Code::Unsupported),
        (
            Kind::Swipe {
                direction: ScrollDirection::Left,
            },
            Code::Unsupported,
        ),
    ] {
        let screen = screen(vec![N::new(Role::Cell).label("Row")]);
        let error = draft(&plan(&["Row"]), vec![on(kind, &screen, "e2")]).unwrap_err();
        assert_eq!(error.code, code);
    }
}

#[test]
fn refuses_a_target_on_a_system_surface() {
    let screen = screen_with(
        &N::new(Role::Application).label("SampleApp"),
        &[N::new(Role::Alert)
            .label("Allow?")
            .children(vec![N::new(Role::Button).label("Allow")])],
    );
    let error = draft(&plan(&["Allow"]), vec![on(Kind::Tap, &screen, "e3")]).unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
}

#[test]
fn refuses_an_action_without_its_element() {
    assert!(trace::Action::new(SystemTime::now(), Kind::Tap, None, Outcome::Changed).is_err());
}

#[test]
fn a_decoded_action_without_its_element_is_refused() {
    let screen = screen(vec![N::new(Role::Button).label("Go")]);
    let mut entry = serde_json::to_value(on(Kind::Tap, &screen, "e2")).unwrap();
    entry["action"]["_0"]
        .as_object_mut()
        .unwrap()
        .remove("target")
        .unwrap();
    let decoded: Entry = serde_json::from_value(entry).unwrap();
    let error = draft(&plan(&["Go"]), vec![decoded]).unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
}

#[test]
fn a_relaunch_keeps_the_apps_data_unless_it_cleared() {
    let entries = vec![
        bare(Kind::Relaunch { clear_state: false }),
        bare(Kind::Relaunch { clear_state: true }),
    ];
    let flow = draft(&plan(&["Relaunch"]), entries).unwrap();
    let launches: Vec<bool> = flow
        .steps
        .iter()
        .filter_map(|step| match &step.action {
            Action::LaunchApp(launch) => Some(launch.clear_state),
            _ => None,
        })
        .collect();
    assert_eq!(launches, [false, true]);
    assert_eq!(
        intents(&flow),
        ["Relaunch the app", "Relaunch the app with no data"]
    );
}

/// Only `tapOn` can run a point, so a step that needs one for anything else is refused.
#[test]
fn writes_a_point_only_for_a_tap() {
    let other = screen(vec![N::new(Role::Image)]);
    let gone = target(&screen(vec![N::new(Role::Button).label("Go")]), "e2").fingerprint;
    let element = trace::Target::new(gone, other);
    let tap = trace::Action::new(
        SystemTime::now(),
        Kind::Tap,
        Some(element.clone()),
        Outcome::Changed,
    )
    .unwrap();
    let flow = draft(&plan(&["Go"]), vec![Entry::Action(tap.clone())]).unwrap();
    assert_eq!(flow.steps.len(), 1);
    assert!(
        flow.steps[0]
            .note
            .as_deref()
            .is_some_and(|note| note.starts_with("Grade F"))
    );

    let fill = trace::Action::new(
        SystemTime::now(),
        Kind::Fill {
            text: "hi".to_owned(),
        },
        Some(element),
        Outcome::Changed,
    )
    .unwrap();
    let scroll = bare(Kind::Scroll {
        direction: ScrollDirection::Down,
    });
    for entries in [vec![Entry::Action(fill)], vec![scroll, Entry::Action(tap)]] {
        let error = draft(&plan(&["Go"]), entries).unwrap_err();
        assert_eq!(error.code, Code::InvalidArguments);
    }
}

#[test]
fn a_wait_with_no_step_gives_its_time_to_the_next_one() {
    let alert = screen_with(
        &N::new(Role::Application).label("SampleApp"),
        &[N::new(Role::Alert)
            .label("Allow?")
            .children(vec![N::new(Role::Button).label("Allow")])],
    );
    let screen = screen(vec![N::new(Role::Button).label("Continue")]);
    let entries = vec![
        on(
            wait(WaitState::Visible, Some("Allow?"), Duration::from_secs(8)),
            &alert,
            "e2",
        ),
        bare(Kind::HandleAlert {
            response: trace::AlertResponse::Accept,
        }),
        bare(wait(
            WaitState::Visible,
            Some("Ready"),
            Duration::from_secs(9),
        )),
        on(Kind::Tap, &screen, "e2"),
        bare(wait(
            WaitState::Gone,
            Some("Loading"),
            Duration::from_secs(1),
        )),
    ];
    let flow = draft(&plan(&["Wait"]), entries).unwrap();
    assert_eq!(
        steps(&flow.yaml()),
        r#"steps:
  - id: s1
    intent: Accept the alert
    handleAlert:
      action: accept
    timeoutMs: 16000
  - id: s2
    intent: "Tap “Continue”"
    tapOn:
      selector: { role: button, label: "Continue" }
    timeoutMs: 18000
  - id: s3
    intent: "Wait for “Loading” to go"
    waitFor:
      selector: { text: "Loading" }
      state: absent
"#
    );
}

#[test]
fn leaves_redacted_secrets_out_of_selectors_and_assertions() {
    let screen = screen(vec![
        N::new(Role::StaticText).text("Signed in as ${secrets.USER}"),
        N::new(Role::StaticText).text("Hello"),
    ]);
    let entries = vec![finish(
        "Done",
        vec![assertion(
            "Says who is signed in",
            text("Signed in as ${secrets.USER}"),
            &screen,
            "e2",
        )],
    )];
    let flow = draft(&plan(&["Check"]), entries).unwrap();
    assert_eq!(
        steps(&flow.yaml()),
        r#"steps:
  - id: s1
    intent: Says who is signed in
    assertVisible:
      selector: { role: staticText, index: 0 }
    note: "The text holds a secret, which flows can't assert: this checks the element shows"
"#
    );
}

/// An intent is prose for people and agents: a typed secret or variable is named by its field,
/// never by its `${…}` placeholder, which stays only in the step's text. A literal is quoted.
#[test]
fn intents_name_the_field_not_the_placeholder() {
    let screen = screen(vec![
        N::new(Role::TextField).id("email").label("Email"),
        N::new(Role::TextField).id("nick").label("Nickname"),
        N::new(Role::SecureTextField).id("pw").label("Password"),
    ]);
    let entries = vec![
        on(
            Kind::Fill {
                text: "ada@example.com".to_owned(),
            },
            &screen,
            "e2",
        ),
        on(
            Kind::Fill {
                text: "Ada".to_owned(),
            },
            &screen,
            "e3",
        ),
        on(
            Kind::FillSecret {
                name: "PASSWORD".to_owned(),
            },
            &screen,
            "e4",
        ),
    ];
    let plan = Plan::with(
        vec![
            "Type".to_owned(),
            "Type more".to_owned(),
            "Secret".to_owned(),
        ],
        Vec::new(),
        vec!["EMAIL".to_owned()],
        vec!["PASSWORD".to_owned()],
        Vec::new(),
    )
    .unwrap();
    let flow = draft_with(
        &plan,
        entries,
        &HashMap::from([("EMAIL".to_owned(), "ada@example.com".to_owned())]),
    )
    .unwrap();
    let yaml = flow.yaml();
    assert!(yaml.contains(r#"text: "${vars.EMAIL}""#), "{yaml}");
    assert!(yaml.contains(r#"text: "${secrets.PASSWORD}""#), "{yaml}");
    for intent in intents(&flow) {
        assert!(!intent.contains("${"), "{intent}");
    }
    assert!(
        intents(&flow)
            .iter()
            .any(|intent| intent.contains("Type into"))
    );
    assert!(
        intents(&flow)
            .iter()
            .any(|intent| intent.contains("Type “Ada” into"))
    );
}

#[test]
fn writes_a_variables_value_as_the_variable_everywhere() {
    let screen = screen(vec![
        N::new(Role::Cell)
            .label("ada")
            .children(vec![N::new(Role::Button).label("Open")]),
        N::new(Role::StaticText).id("user").text("ada"),
    ]);
    let entries = vec![
        on(Kind::Tap, &screen, "e2"),
        finish(
            "Done",
            vec![assertion("Shows the user", text("ada"), &screen, "e4")],
        ),
    ];
    let plan = Plan::with(
        vec!["Open".to_owned()],
        Vec::new(),
        vec!["USER".to_owned()],
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    let flow = draft_with(
        &plan,
        entries,
        &HashMap::from([("USER".to_owned(), "ada".to_owned())]),
    )
    .unwrap();
    assert_eq!(
        steps(&flow.yaml()),
        r#"steps:
  - id: s1
    intent: "Tap “ada”"
    tapOn:
      selector: { role: cell, label: "${vars.USER}" }
  - id: s2
    intent: Shows the user
    assertText:
      selector: { id: "user" }
      equals: "${vars.USER}"
"#
    );
}

#[test]
fn a_scroll_keeps_the_plan_step_it_ended_in_and_stops_at_a_relaunch() {
    let screen = screen(vec![N::new(Role::Button).label("Delete")]);
    let down = || {
        bare(Kind::Scroll {
            direction: ScrollDirection::Down,
        })
    };
    let entries = vec![
        down(),
        boundary("Find the delete button"),
        on(Kind::Tap, &screen, "e2"),
        boundary("Delete the account"),
        down(),
        bare(Kind::Relaunch { clear_state: false }),
        on(Kind::Tap, &screen, "e2"),
    ];
    let flow = draft(&plan(&["Delete"]), entries).unwrap();
    assert_eq!(
        intents(&flow),
        [
            "Find the delete button",
            "Delete the account",
            "Relaunch the app",
            "Tap “Delete”",
        ]
    );
}

/// The fixture's Pay screen as it was recorded (#342): the List's `tab.pay` isn't in every
/// snapshot, its rows are.
fn pay(list: N) -> Snapshot {
    let row = |label: &str, y: f64| {
        N::new(Role::StaticText)
            .text(label)
            .frame(20.0, y, 360.0, 52.0)
    };
    screen(vec![list.frame(0.0, 0.0, 400.0, 800.0).children(vec![
            // Scrolled half out.
            row("Spending insights", -9.0),
            row("Card controls", 303.0),
            row("Freeze card", 355.0),
            N::new(Role::Button)
                .label("Single-use card")
                .frame(20.0, 563.0, 360.0, 52.0),
            row("Limits", 719.0),
        ])])
}

fn shows(screen: &Snapshot, r#ref: &str, entries: Vec<Entry>) -> String {
    let shown = assertion("The list is shown again", Check::Visible, screen, r#ref);
    let mut entries = entries;
    entries.push(finish("Done", vec![shown]));
    let flow = draft(&plan(&["Look at Pay"]), entries).unwrap();
    steps(&flow.yaml()).to_owned()
}

#[test]
fn asserts_what_a_list_holds_rather_than_the_list() {
    let pay = pay(N::new(Role::List).id("tab.pay"));
    // What the journey tapped, however far from the middle.
    let tapped = shows(&pay, "e2", vec![on(Kind::Tap, &pay, "e6")]);
    assert!(
        tapped.ends_with(
            "  - id: s2\n    intent: The list is shown again\n    assertVisible:\n      \
             selector: { role: button, label: \"Single-use card\", childOf: { role: list } }\n    \
             note: \"Stands in for “tab.pay”, which isn't always reported\"\n"
        ),
        "{tapped}"
    );
    // Else a named control, not a row's text.
    let untouched = shows(&pay, "e2", Vec::new());
    assert!(
        untouched.contains("label: \"Single-use card\", childOf: { role: list }"),
        "{untouched}"
    );
}

#[test]
fn recognises_what_was_tapped_when_the_list_had_no_identifier_then() {
    let row = |label: &str, y: f64| N::new(Role::Button).label(label).frame(0.0, y, 400.0, 50.0);
    let listed = |list: N| {
        screen(vec![
            list.frame(0.0, 0.0, 400.0, 800.0)
                .children(vec![row("Middle", 375.0), row("Tapped", 700.0)]),
        ])
    };
    let without = listed(N::new(Role::List));
    let with = listed(N::new(Role::List).id("tab.pay"));
    let flow = shows(&with, "e2", vec![on(Kind::Tap, &without, "e4")]);
    assert!(
        flow.contains(
            "selector: { role: button, label: \"Tapped\", childOf: { role: list } }\n    note"
        ),
        "{flow}"
    );
}

#[test]
fn prefers_an_identifier_inside_a_scroll_view() {
    let home = screen(vec![
        N::new(Role::ScrollView)
            .id("tab.home")
            .frame(0.0, 0.0, 400.0, 800.0)
            .children(vec![
                N::new(Role::StaticText).text("Balance"),
                N::new(Role::StaticText).id("home.greeting").text("Hello"),
            ]),
    ]);
    let flow = shows(&home, "e2", Vec::new());
    assert!(
        flow.contains("selector: { id: \"home.greeting\", childOf: { role: scrollView } }"),
        "{flow}"
    );
}

#[test]
fn asserts_the_container_when_nothing_inside_names_it_better() {
    let list = |children: Vec<N>| {
        screen(vec![
            N::new(Role::List)
                .id("tab.pay")
                .frame(0.0, 0.0, 400.0, 800.0)
                .children(children),
        ])
    };
    // Unnamed, or data: a balance, a date, a row's text.
    for held in [
        vec![N::new(Role::Cell), N::new(Role::Image).id("chevron")],
        vec![
            N::new(Role::StaticText).label("$42.10").text("$42.10"),
            N::new(Role::StaticText).text("Coffee"),
            N::new(Role::Button).label("Rent, 1 March"),
        ],
    ] {
        let flow = shows(&list(held), "e2", Vec::new());
        assert!(flow.contains("selector: { id: \"tab.pay\" }"), "{flow}");
    }
}

/// The trace's dates encode as ISO 8601 in whole seconds (`crampet_primitives::wire`), as the
/// session folder's `trace.json` has them, so this one is on a whole second; Swift's test uses
/// `JSONEncoder`'s default, which keeps fractions.
#[test]
fn trace_round_trips_through_json() {
    let at = SystemTime::UNIX_EPOCH + Duration::from_hours(490_000);
    let screen = screen(vec![N::new(Role::Button).id("go").label("Go")]);
    let action = |kind: Kind, target: Option<trace::Target>, outcome: Outcome| {
        Entry::Action(trace::Action::new(at, kind, target, outcome).unwrap())
    };
    let trace = InteractionTrace::new(vec![
        action(
            Kind::Fill {
                text: "hi".to_owned(),
            },
            Some(target(&screen, "e2")),
            Outcome::Changed,
        ),
        action(
            wait(WaitState::Gone, Some("Go"), Duration::from_millis(1_500)),
            Some(target(&screen, "e2")),
            Outcome::Changed,
        ),
        action(
            Kind::HandleAlert {
                response: trace::AlertResponse::Tap {
                    button: "OK".to_owned(),
                },
            },
            None,
            Outcome::Failed {
                message: "no alert".to_owned(),
            },
        ),
        Entry::StepBoundary {
            at: SystemTime::UNIX_EPOCH,
            intent: "Go".to_owned(),
            assertions: Vec::new(),
        },
        Entry::Finish(Finish {
            at,
            summary: "Went".to_owned(),
            assertions: vec![assertion("Go shows", Check::Visible, &screen, "e2")],
        }),
    ]);
    let decoded: InteractionTrace =
        serde_json::from_str(&serde_json::to_string(&trace).unwrap()).unwrap();
    assert_eq!(decoded, trace);
}

fn checking(intent: &str, assertions: Vec<ProposedAssertion>) -> Entry {
    Entry::StepBoundary {
        // A whole second: the trace file keeps no more (see `trace_round_trips_through_json`).
        at: SystemTime::UNIX_EPOCH + Duration::from_hours(490_000),
        intent: intent.to_owned(),
        assertions,
    }
}

fn report(plan: &Plan, entries: Vec<Entry>) -> (Flow, Vec<String>) {
    let drafted = Synthesizer::default()
        .draft_reporting(
            &header(),
            plan,
            &InteractionTrace::new(entries),
            &HashMap::new(),
        )
        .unwrap();
    (drafted.flow, drafted.uncovered)
}

#[test]
fn a_check_made_between_two_steps_lands_between_them() {
    let first = screen(vec![
        N::new(Role::Button).id("next").label("Next"),
        N::new(Role::StaticText).id("title").text("Welcome"),
    ]);
    let second = screen(vec![N::new(Role::Button).id("done").label("Done")]);
    let entries = vec![
        on(Kind::Tap, &first, "e2"),
        checking(
            "Open the next screen",
            vec![assertion("The title shows", text("Welcome"), &first, "e3")],
        ),
        on(Kind::Tap, &second, "e2"),
        boundary("Finish"),
    ];
    let (flow, uncovered) = report(&plan(&["Open the next screen", "Finish"]), entries);
    assert_eq!(
        intents(&flow),
        ["Open the next screen", "The title shows", "Finish"]
    );
    assert_eq!(uncovered, Vec::<String>::new());
}

#[test]
fn finish_repeating_a_check_with_no_action_between_writes_it_once() {
    let screen = screen(vec![N::new(Role::StaticText).id("title").text("Welcome")]);
    let check = || assertion("The title shows", Check::Visible, &screen, "e2");
    let entries = vec![
        checking("Look", vec![check()]),
        finish("Done", vec![check()]),
    ];
    let (flow, _) = report(&plan(&["Look"]), entries);
    assert_eq!(intents(&flow), ["The title shows"]);

    let again = screen_with_tap();
    let entries = vec![
        checking("Look", vec![check()]),
        on(Kind::Tap, &again, "e2"),
        finish("Done", vec![check()]),
    ];
    let (flow, _) = report(&plan(&["Look"]), entries);
    assert_eq!(
        intents(&flow).len(),
        3,
        "an action between: {:?}",
        intents(&flow)
    );
}

fn screen_with_tap() -> Snapshot {
    screen(vec![N::new(Role::Button).id("go").label("Go")])
}

#[test]
fn reports_a_step_that_left_nothing_and_not_one_that_did() {
    let screen = screen_with_tap();
    let check = assertion("Go shows", Check::Visible, &screen, "e2");
    let entries = vec![
        on(Kind::Tap, &screen, "e2"),
        boundary("Tap Go"),
        boundary("Already signed in"),
        checking("Look at Go", vec![check]),
        boundary("Silent"),
        finish("Done", Vec::new()),
    ];
    let (_, uncovered) = report(
        &plan(&["Tap Go", "Already signed in", "Look at Go", "Silent"]),
        entries,
    );
    assert_eq!(uncovered, ["Already signed in", "Silent"]);
}

#[test]
fn the_last_steps_check_on_the_final_screen_covers_it() {
    let screen = screen_with_tap();
    let entries = vec![
        boundary("See Go"),
        finish(
            "Done",
            vec![assertion("Go shows", Check::Visible, &screen, "e2")],
        ),
    ];
    let (_, uncovered) = report(&plan(&["See Go"]), entries);
    assert_eq!(uncovered, Vec::<String>::new());
}

#[test]
fn a_boundary_with_checks_round_trips_and_an_old_one_decodes() {
    let screen = screen_with_tap();
    let entry = checking(
        "Look",
        vec![assertion("Go shows", Check::Visible, &screen, "e2")],
    );
    let at = SystemTime::UNIX_EPOCH;
    let trace = InteractionTrace::new(vec![entry]);
    let decoded: InteractionTrace =
        serde_json::from_str(&serde_json::to_string(&trace).unwrap()).unwrap();
    assert_eq!(decoded, trace);

    let old = InteractionTrace::new(vec![Entry::StepBoundary {
        at,
        intent: "Look".to_owned(),
        assertions: Vec::new(),
    }]);
    let json = serde_json::to_string(&old).unwrap();
    assert!(!json.contains("assertions"), "{json}");
    assert_eq!(
        serde_json::from_str::<InteractionTrace>(&json).unwrap(),
        old
    );
}

fn scrolled() -> (Snapshot, Kind) {
    let list = screen(vec![
        N::new(Role::ScrollView).children(vec![N::new(Role::Cell).id("row.card").label("Card")]),
    ]);
    (
        list,
        Kind::Scroll {
            direction: ScrollDirection::Down,
        },
    )
}

#[test]
fn a_step_that_only_scrolls_is_covered_by_the_scroll_the_next_element_writes() {
    let (list, down) = scrolled();
    let entries = vec![
        on(down, &list, "e2"),
        boundary("Scroll down"),
        on(Kind::Tap, &list, "e3"),
        boundary("Open the card"),
    ];
    let (flow, uncovered) = report(&plan(&["Scroll down", "Open the card"]), entries);
    assert_eq!(uncovered, Vec::<String>::new());
    assert_eq!(intents(&flow)[0], "Scroll down");
}

#[test]
fn a_step_whose_scroll_is_never_written_is_reported() {
    let (list, down) = scrolled();
    let entries = vec![
        on(Kind::Tap, &list, "e3"),
        boundary("Open the card"),
        on(down, &list, "e2"),
        boundary("Scroll down"),
    ];
    let (flow, uncovered) = report(&plan(&["Open the card", "Scroll down"]), entries);
    assert_eq!(flow.steps.len(), 1);
    assert_eq!(uncovered, ["Scroll down"]);

    // A relaunch loses what was scrolled.
    let (list, down) = scrolled();
    let entries = vec![
        on(down, &list, "e2"),
        boundary("Scroll down"),
        act(
            Kind::Relaunch { clear_state: false },
            None,
            Outcome::Changed,
        ),
        boundary("Restart"),
    ];
    let (_, uncovered) = report(&plan(&["Scroll down", "Restart"]), entries);
    assert_eq!(uncovered, ["Scroll down"]);
}

#[test]
fn reports_a_plan_step_the_operator_never_marked() {
    let screen = screen_with_tap();
    let entries = vec![
        on(Kind::Tap, &screen, "e2"),
        boundary(" tap go "),
        on(Kind::Tap, &screen, "e2"),
        boundary("DONE"),
    ];
    let (_, uncovered) = report(&plan(&["Tap Go", "Open Settings", "Done"]), entries);
    assert_eq!(uncovered, ["Open Settings"]);
}

#[test]
fn a_paraphrase_is_not_a_missing_step_and_the_last_step_can_be_unmarked() {
    let screen = screen_with_tap();
    // As many boundaries as steps: the words differ, a step isn't missing.
    let entries = vec![
        on(Kind::Tap, &screen, "e2"),
        boundary("Press Go"),
        on(Kind::Tap, &screen, "e2"),
        boundary("Finish up"),
    ];
    let (_, uncovered) = report(&plan(&["Tap Go", "Done"]), entries);
    assert_eq!(uncovered, Vec::<String>::new());

    // The last step never marked, but its actions came after the last boundary.
    let entries = vec![
        on(Kind::Tap, &screen, "e2"),
        boundary("Tap Go"),
        on(Kind::Tap, &screen, "e2"),
    ];
    let (_, uncovered) = report(&plan(&["Tap Go", "Done"]), entries);
    assert_eq!(uncovered, Vec::<String>::new());

    // Or `finish` checked something.
    let entries = vec![
        on(Kind::Tap, &screen, "e2"),
        boundary("Tap Go"),
        finish(
            "Done",
            vec![assertion("Go shows", Check::Visible, &screen, "e2")],
        ),
    ];
    let (_, uncovered) = report(&plan(&["Tap Go", "Done"]), entries);
    assert_eq!(uncovered, Vec::<String>::new());

    // Neither: it's reported.
    let entries = vec![on(Kind::Tap, &screen, "e2"), boundary("Tap Go")];
    let (_, uncovered) = report(&plan(&["Tap Go", "Done"]), entries);
    assert_eq!(uncovered, ["Done"]);
}
