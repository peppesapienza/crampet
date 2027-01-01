//! A fixed trace becomes this flow file, with no model involved (boundary 4).

use crate::support;

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use crampet_authoring::Plan;
use crampet_authoring::synthesizer::{Header, Synthesizer};
use crampet_device::trace::{
    self, Check, Entry, Finish, Kind, Outcome, ProposedAssertion, WaitState,
};
use crampet_device::{InteractionTrace, ScrollDirection, Snapshot};
use crampet_flows::{AppLaunch, Flow, Template};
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

/// A plan of one intent that may write these variables and secrets.
fn plan_with(intents: &[&str], vars: &[&str], secrets: &[&str]) -> Plan {
    let strings = |items: &[&str]| items.iter().map(|&item| item.to_owned()).collect();
    Plan::with(
        strings(intents),
        Vec::new(),
        strings(vars),
        strings(secrets),
        Vec::new(),
    )
    .unwrap()
}

fn fill(text: &str) -> Kind {
    Kind::Fill {
        text: text.to_owned(),
    }
}

fn fill_secret(name: &str) -> Kind {
    Kind::FillSecret {
        name: name.to_owned(),
    }
}

fn scroll_down() -> Kind {
    Kind::Scroll {
        direction: ScrollDirection::Down,
    }
}

fn intents(flow: &Flow) -> Vec<&str> {
    flow.steps.iter().map(|step| step.intent.as_str()).collect()
}

/// Sign in, then open Settings: with a refused tap, a note, a user's message and an unchanged
/// hide of the keyboard, none of which are steps.
fn sign_in_journey() -> Vec<Entry> {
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

    vec![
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
        on(fill("ada@example.com"), &sign_in, "e2"),
        on(fill_secret("TEST_USER_PASSWORD"), &sign_in, "e3"),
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
    ]
}

#[test]
fn a_journey_becomes_its_flow_file() {
    // Given a recorded sign-in, with the email as a variable and the password as a secret
    let entries = sign_in_journey();
    let plan = plan_with(
        &["Sign in", "Open Settings"],
        &["TEST_USER_EMAIL"],
        &["TEST_USER_PASSWORD"],
    );
    let variables = HashMap::from([
        ("TEST_USER_EMAIL".to_owned(), "ada@example.com".to_owned()),
        ("UNUSED".to_owned(), "Ada".to_owned()),
    ]);

    // When drafting
    let flow = draft_with(&plan, entries, &variables).unwrap();

    // Then this is the flow file, and the strict reader takes it as it is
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
    assert_eq!(Flow::parse(&flow.yaml(), None).unwrap(), flow);
}

/// id → role and label → the same inside an ancestor → index → point (docs/06-agents.md §1).
#[test]
fn the_best_selector_that_finds_the_element_alone_is_picked() {
    // Given elements that need ever weaker selectors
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

    // When drafting
    let flow = draft(&plan(&["Delete cards"]), entries).unwrap();

    // Then id, then inside an ancestor, then by position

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
fn only_a_wait_no_action_follows_is_written() {
    // Given waits that ended in various ways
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

    // When drafting
    let flow = draft(&plan(&["Wait"]), entries).unwrap();

    // Then each is a waitFor, with a timeout only when the default is too short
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
fn a_scroll_is_written_as_scrolling_to_the_next_element_acted_on() {
    // Given scrolls, some of which did nothing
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

    // When drafting
    let flow = draft(&plan(&["Open the single-use card"]), entries).unwrap();

    // Then there's one scrollUntilVisible before the tap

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
fn the_last_finish_wins_after_a_rejected_recording() {
    // Given two `finish`es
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

    // When drafting
    let flow = draft(&plan(&["Finish"]), entries).unwrap();

    // Then only the second one's assertion is written
    assert_eq!(intents(&flow), ["Tap “Done”", "Says Done"]);
}

#[test]
fn a_gesture_flows_cant_say_is_unsupported() {
    for (name, kind) in [
        ("long press", Kind::LongPress),
        (
            "swipe",
            Kind::Swipe {
                direction: ScrollDirection::Left,
            },
        ),
    ] {
        // Given a trace with the gesture
        let screen = screen(vec![N::new(Role::Cell).label("Row")]);

        // When drafting
        let error = draft(&plan(&["Row"]), vec![on(kind, &screen, "e2")]).unwrap_err();

        // Then it can't be a flow
        assert_eq!(error.code, Code::Unsupported, "{name}");
    }
}

#[test]
fn a_decoded_action_without_its_element_is_refused() {
    // Given a trace file whose tap lost its target
    let screen = screen(vec![N::new(Role::Button).label("Go")]);
    let mut entry = serde_json::to_value(on(Kind::Tap, &screen, "e2")).unwrap();
    entry["action"]["_0"]
        .as_object_mut()
        .unwrap()
        .remove("target")
        .unwrap();
    let decoded: Entry = serde_json::from_value(entry).unwrap();

    // When drafting
    let error = draft(&plan(&["Go"]), vec![decoded]).unwrap_err();

    // Then it's refused
    assert_eq!(error.code, Code::InvalidArguments);
}

/// Only `tapOn` can run a point, so a step that needs one for anything else is refused.
#[test]
fn a_point_is_written_only_for_a_tap() {
    // Given an element that the screen it was traced on doesn't have
    let other = screen(vec![N::new(Role::Image)]);
    let gone = target(&screen(vec![N::new(Role::Button).label("Go")]), "e2").fingerprint;
    let element = trace::Target::new(gone, other);
    let action = |kind| {
        Entry::Action(
            trace::Action::new(
                SystemTime::now(),
                kind,
                Some(element.clone()),
                Outcome::Changed,
            )
            .unwrap(),
        )
    };

    // When / Then a tap on it is a Grade F step
    let flow = draft(&plan(&["Go"]), vec![action(Kind::Tap)]).unwrap();
    assert_eq!(flow.steps.len(), 1);
    let note = flow.steps[0].note.as_deref();
    assert!(
        note.is_some_and(|note| note.starts_with("Grade F")),
        "{note:?}"
    );

    for (name, entries) in [
        ("typing", vec![action(fill("hi"))]),
        (
            "scrolling to it",
            vec![bare(scroll_down()), action(Kind::Tap)],
        ),
    ] {
        // When / Then anything else is refused
        let error = draft(&plan(&["Go"]), entries).unwrap_err();
        assert_eq!(error.code, Code::InvalidArguments, "{name}");
    }
}

#[test]
fn a_wait_with_no_step_gives_its_time_to_the_next_one() {
    // Given waits on what no step can select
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

    // When drafting
    let flow = draft(&plan(&["Wait"]), entries).unwrap();

    // Then the next step waits that long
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
fn a_redacted_secret_is_left_out_of_selectors_and_assertions() {
    // Given a text that shows a secret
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

    // When drafting
    let flow = draft(&plan(&["Check"]), entries).unwrap();

    // Then it's only asserted to show, by position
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
    // Given a variable, a literal and a secret typed
    let screen = screen(vec![
        N::new(Role::TextField).id("email").label("Email"),
        N::new(Role::TextField).id("nick").label("Nickname"),
        N::new(Role::SecureTextField).id("pw").label("Password"),
    ]);
    let entries = vec![
        on(fill("ada@example.com"), &screen, "e2"),
        on(fill("Ada"), &screen, "e3"),
        on(fill_secret("PASSWORD"), &screen, "e4"),
    ];
    let plan = plan_with(&["Type", "Type more", "Secret"], &["EMAIL"], &["PASSWORD"]);
    let variables = HashMap::from([("EMAIL".to_owned(), "ada@example.com".to_owned())]);

    // When drafting
    let flow = draft_with(&plan, entries, &variables).unwrap();

    // Then the text holds the placeholders and the intents don't
    let yaml = flow.yaml();
    assert!(yaml.contains(r#"text: "${vars.EMAIL}""#), "{yaml}");
    assert!(yaml.contains(r#"text: "${secrets.PASSWORD}""#), "{yaml}");
    let intents = intents(&flow);
    assert!(
        intents.iter().all(|intent| !intent.contains("${")),
        "{intents:?}"
    );
    assert!(intents.iter().any(|intent| intent.contains("Type into")));
    assert!(
        intents
            .iter()
            .any(|intent| intent.contains("Type “Ada” into"))
    );
}

#[test]
fn a_scroll_keeps_the_plan_step_it_ended_in_and_stops_at_a_relaunch() {
    // Given a scroll before a boundary, and one before a relaunch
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

    // When drafting
    let flow = draft(&plan(&["Delete"]), entries).unwrap();

    // Then the first takes its step's intent and the second is dropped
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
fn a_list_is_asserted_by_what_it_holds() {
    // Given the Pay list, whose identifier isn't always reported
    let pay = pay(N::new(Role::List).id("tab.pay"));
    // When / Then what the journey tapped stands in, however far from the middle
    let tapped = shows(&pay, "e2", vec![on(Kind::Tap, &pay, "e6")]);
    assert!(
        tapped.ends_with(
            "  - id: s2\n    intent: The list is shown again\n    assertVisible:\n      \
             selector: { role: button, label: \"Single-use card\", childOf: { role: list } }\n    \
             note: \"Stands in for “tab.pay”, which isn't always reported\"\n"
        ),
        "{tapped}"
    );
    // When / Then else a named control does, not a row's text
    let untouched = shows(&pay, "e2", Vec::new());
    assert!(
        untouched.contains("label: \"Single-use card\", childOf: { role: list }"),
        "{untouched}"
    );
}

#[test]
fn what_was_tapped_is_recognised_when_the_list_had_no_identifier_then() {
    // Given a tap traced while the list had no identifier
    let row = |label: &str, y: f64| N::new(Role::Button).label(label).frame(0.0, y, 400.0, 50.0);
    let listed = |list: N| {
        screen(vec![
            list.frame(0.0, 0.0, 400.0, 800.0)
                .children(vec![row("Middle", 375.0), row("Tapped", 700.0)]),
        ])
    };
    let without = listed(N::new(Role::List));
    let with = listed(N::new(Role::List).id("tab.pay"));

    // When the list is asserted with one
    let flow = shows(&with, "e2", vec![on(Kind::Tap, &without, "e4")]);

    // Then the tapped row stands in
    assert!(
        flow.contains(
            "selector: { role: button, label: \"Tapped\", childOf: { role: list } }\n    note"
        ),
        "{flow}"
    );
}

#[test]
fn an_identified_element_inside_a_scroll_view_stands_for_it() {
    // Given a scroll view holding an identified greeting
    let home = screen(vec![
        N::new(Role::ScrollView)
            .id("tab.home")
            .frame(0.0, 0.0, 400.0, 800.0)
            .children(vec![
                N::new(Role::StaticText).text("Balance"),
                N::new(Role::StaticText).id("home.greeting").text("Hello"),
            ]),
    ]);

    // When the scroll view is asserted
    let flow = shows(&home, "e2", Vec::new());

    // Then the greeting stands in
    assert!(
        flow.contains("selector: { id: \"home.greeting\", childOf: { role: scrollView } }"),
        "{flow}"
    );
}

#[test]
fn the_container_is_asserted_when_nothing_inside_names_it_better() {
    let list = |children: Vec<N>| {
        screen(vec![
            N::new(Role::List)
                .id("tab.pay")
                .frame(0.0, 0.0, 400.0, 800.0)
                .children(children),
        ])
    };
    // Given only unnamed elements, or data: a balance, a date, a row's text
    for held in [
        vec![N::new(Role::Cell), N::new(Role::Image).id("chevron")],
        vec![
            N::new(Role::StaticText).label("$42.10").text("$42.10"),
            N::new(Role::StaticText).text("Coffee"),
            N::new(Role::Button).label("Rent, 1 March"),
        ],
    ] {
        // When / Then the list itself is asserted
        let flow = shows(&list(held), "e2", Vec::new());
        assert!(flow.contains("selector: { id: \"tab.pay\" }"), "{flow}");
    }
}

fn checking(intent: &str, assertions: Vec<ProposedAssertion>) -> Entry {
    Entry::StepBoundary {
        // A whole second: the trace file keeps no more.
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
    // Given a check on the first step's boundary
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

    // When drafting
    let (flow, uncovered) = report(&plan(&["Open the next screen", "Finish"]), entries);

    // Then the assertion sits between the taps
    assert_eq!(
        intents(&flow),
        ["Open the next screen", "The title shows", "Finish"]
    );
    assert_eq!(uncovered, Vec::<String>::new());
}

fn go_screen() -> Snapshot {
    screen(vec![N::new(Role::Button).id("go").label("Go")])
}

fn go_shows(screen: &Snapshot) -> ProposedAssertion {
    assertion("Go shows", Check::Visible, screen, "e2")
}

#[test]
fn a_repeated_check_is_written_again_only_after_an_action() {
    let screen = go_screen();
    for (name, between, expected) in [
        ("no action between", vec![], vec!["Go shows"]),
        (
            "an action between",
            vec![on(Kind::Tap, &screen, "e2")],
            vec!["Go shows", "Tap “Go”", "Go shows"],
        ),
    ] {
        // Given `finish` repeating an earlier check
        let mut entries = vec![checking("Look", vec![go_shows(&screen)])];
        entries.extend(between);
        entries.push(finish("Done", vec![go_shows(&screen)]));

        // When drafting
        let (flow, _) = report(&plan(&["Look"]), entries);

        // Then it's there once per action
        assert_eq!(intents(&flow), expected, "{name}");
    }
}

#[test]
fn a_boundary_with_checks_round_trips_and_an_old_one_decodes() {
    for (name, assertions, written) in [
        ("with a check", vec![go_shows(&go_screen())], true),
        ("as written before checks", Vec::new(), false),
    ] {
        // Given a trace with the boundary
        let trace = InteractionTrace::new(vec![checking("Look", assertions)]);

        // When writing and reading it
        let json = serde_json::to_string(&trace).unwrap();
        let decoded: InteractionTrace = serde_json::from_str(&json).unwrap();

        // Then it's the same, and an empty list isn't written
        assert_eq!(decoded, trace, "{name}");
        assert_eq!(json.contains("assertions"), written, "{name}: {json}");
    }
}

/// A screen with a card below the fold of a scroll view.
fn card_list() -> Snapshot {
    screen(vec![N::new(Role::ScrollView).children(vec![
        N::new(Role::Cell).id("row.card").label("Card"),
    ])])
}

#[test]
fn a_step_that_only_scrolls_is_written_by_the_next_elements_scroll() {
    // Given a step that only scrolled
    let list = card_list();
    let entries = vec![
        on(scroll_down(), &list, "e2"),
        boundary("Scroll down"),
        on(Kind::Tap, &list, "e3"),
        boundary("Open the card"),
    ];

    // When drafting
    let (flow, uncovered) = report(&plan(&["Scroll down", "Open the card"]), entries);

    // Then the scroll step carries its intent
    assert_eq!(uncovered, Vec::<String>::new());
    assert_eq!(intents(&flow)[0], "Scroll down");
}

/// Name, the plan's intents, the trace, the steps reported missing.
type Coverage = (
    &'static str,
    &'static [&'static str],
    Vec<Entry>,
    &'static [&'static str],
);

#[test]
fn a_plan_step_that_left_no_flow_step_is_reported() {
    let go = go_screen();
    let list = card_list();
    let tap = || on(Kind::Tap, &go, "e2");
    let done = || finish("Done", vec![go_shows(&go)]);
    let cases: [Coverage; 9] = [
        (
            "boundaries with nothing in them",
            &["Tap Go", "Already signed in", "Look at Go", "Silent"],
            vec![
                tap(),
                boundary("Tap Go"),
                boundary("Already signed in"),
                checking("Look at Go", vec![go_shows(&go)]),
                boundary("Silent"),
                finish("Done", Vec::new()),
            ],
            &["Already signed in", "Silent"],
        ),
        (
            "the last step's check on the final screen",
            &["See Go"],
            vec![boundary("See Go"), done()],
            &[],
        ),
        (
            "a scroll nothing acts on",
            &["Open the card", "Scroll down"],
            vec![
                on(Kind::Tap, &list, "e3"),
                boundary("Open the card"),
                on(scroll_down(), &list, "e2"),
                boundary("Scroll down"),
            ],
            &["Scroll down"],
        ),
        (
            "a scroll a relaunch loses",
            &["Scroll down", "Restart"],
            vec![
                on(scroll_down(), &list, "e2"),
                boundary("Scroll down"),
                bare(Kind::Relaunch { clear_state: false }),
                boundary("Restart"),
            ],
            &["Scroll down"],
        ),
        (
            "a step never marked, whatever the case",
            &["Tap Go", "Open Settings", "Done"],
            vec![tap(), boundary(" tap go "), tap(), boundary("DONE")],
            &["Open Settings"],
        ),
        (
            "paraphrases, one boundary per step",
            &["Tap Go", "Done"],
            vec![tap(), boundary("Press Go"), tap(), boundary("Finish up")],
            &[],
        ),
        (
            "last step unmarked, with actions",
            &["Tap Go", "Done"],
            vec![tap(), boundary("Tap Go"), tap()],
            &[],
        ),
        (
            "last step unmarked, with a check",
            &["Tap Go", "Done"],
            vec![tap(), boundary("Tap Go"), done()],
            &[],
        ),
        (
            "last step unmarked, with nothing",
            &["Tap Go", "Done"],
            vec![tap(), boundary("Tap Go")],
            &["Done"],
        ),
    ];
    for (name, planned, entries, expected) in cases {
        // When drafting the trace
        let (_, uncovered) = report(&plan(planned), entries);

        // Then these steps are missing
        assert_eq!(uncovered, expected, "{name}");
    }
}
