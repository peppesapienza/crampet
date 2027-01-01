//! A project's flows as a set: ids, `runFlow` calls, selection and saving.

use crampet_flows::{Flow, FlowLibrary};
use crampet_primitives::FlowId;
use crampet_primitives::error::Code;

fn library(files: &[(&str, String)]) -> Result<FlowLibrary, crampet_primitives::CrampetError> {
    FlowLibrary::from_files(
        &files
            .iter()
            .map(|(path, text)| ((*path).to_owned(), text.clone()))
            .collect(),
    )
}

fn id(raw: &str) -> FlowId {
    FlowId::new(raw)
}

fn ids(flows: &[Flow]) -> Vec<&str> {
    flows.iter().map(|flow| flow.id.as_str()).collect()
}

/// The ids of the flows `selecting` runs.
fn selected(
    library: &FlowLibrary,
    flow_ids: &[&str],
    tags: &[&str],
    environment: Option<&str>,
) -> Vec<String> {
    let flow_ids: Vec<FlowId> = flow_ids.iter().map(|raw| id(raw)).collect();
    let tags: Vec<String> = tags.iter().map(|tag| (*tag).to_owned()).collect();
    library
        .selecting(&flow_ids, &tags, environment)
        .unwrap()
        .flows
        .iter()
        .map(|flow| flow.id.to_string())
        .collect()
}

#[test]
fn flows_are_found_by_id_wherever_their_files_are() {
    // Given files whose paths don't follow their ids
    let library = library(&[
        (
            "pay/card.flow.yaml",
            flow_file("pay.single-use-card", &[], &[], &["auth.login"]),
        ),
        ("login.flow.yaml", flow_file("auth.login", &[], &[], &[])),
    ])
    .unwrap();

    // When / Then each flow is found by its id
    assert_eq!(ids(&library.flows), ["auth.login", "pay.single-use-card"]);
    assert_eq!(library.path(&id("auth.login")), Some("login.flow.yaml"));
    assert_eq!(
        library
            .flow(&id("pay.single-use-card"))
            .unwrap()
            .steps
            .len(),
        2
    );

    // And an unknown id isn't
    assert!(library.flow(&id("auth.logout")).is_err());
}

#[test]
fn two_flows_with_one_id_are_refused() {
    // When two files share an id
    let error = library(&[
        (
            "auth/login.flow.yaml",
            flow_file("auth.login", &[], &[], &[]),
        ),
        (
            "old/login.flow.yaml",
            flow_file("auth.login", &[], &[], &[]),
        ),
    ])
    .unwrap_err();

    // Then both files are named
    assert_eq!(error.code, Code::FlowInvalid);
    assert_eq!(
        error.message,
        "auth/login.flow.yaml, old/login.flow.yaml all have the id `auth.login`"
    );
}

#[test]
fn a_run_flow_to_a_missing_flow_is_refused_at_its_line() {
    // When a flow calls one that isn't there
    let error = library(&[(
        "pay/card.flow.yaml",
        flow_file("pay.card", &[], &[], &["auth.login"]),
    )])
    .unwrap_err();

    // Then the line and step are named
    assert_eq!(error.code, Code::FlowInvalid);
    assert_eq!(
        error.message,
        "pay/card.flow.yaml:11:21: step c1: `runFlow` calls `auth.login`, and no flow has that id"
    );
}

#[test]
fn every_problem_is_reported_at_once() {
    // When two things are wrong, and one flow calls a broken one
    let error = library(&[
        ("a.flow.yaml", flow_file("a", &[], &[], &[])),
        ("b.flow.yaml", flow_file("a", &[], &[], &[])),
        ("c.flow.yaml", "crampet: 0\nid: c\n".to_owned()),
        // Calls the flow that doesn't read: reported once, by c.flow.yaml.
        ("d.flow.yaml", flow_file("d", &[], &[], &["c"])),
    ])
    .unwrap_err();

    // Then each problem is listed once
    assert!(
        error
            .message
            .starts_with("2 problems with the flows:\n- a.flow.yaml, b.flow.yaml all have"),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("\n- c.flow.yaml"),
        "{}",
        error.message
    );
}

#[test]
fn flows_are_selected_by_id_or_tag() {
    // Given tagged and untagged flows
    let library = library(&[
        (
            "a.flow.yaml",
            flow_file("auth.login", &["smoke", "auth"], &[], &[]),
        ),
        ("b.flow.yaml", flow_file("pay.card", &["pay"], &[], &[])),
        ("c.flow.yaml", flow_file("settings.open", &[], &[], &[])),
    ])
    .unwrap();

    // When / Then ids and tags add up, and none selects all
    assert_eq!(
        selected(&library, &[], &[], None),
        ["auth.login", "pay.card", "settings.open"]
    );
    assert_eq!(
        selected(&library, &["settings.open"], &[], None),
        ["settings.open"]
    );
    assert_eq!(selected(&library, &[], &["smoke"], None), ["auth.login"]);
    assert_eq!(
        selected(&library, &["settings.open"], &["pay", "auth"], None),
        ["auth.login", "pay.card", "settings.open"]
    );
}

#[test]
fn an_id_or_tag_nothing_has_is_refused() {
    // Given one flow
    let library =
        library(&[("a.flow.yaml", flow_file("auth.login", &["smoke"], &[], &[]))]).unwrap();

    // When / Then a misspelt id is refused
    let error = library
        .selecting(&[id("auth.logn")], &[], None)
        .unwrap_err();
    assert_eq!(error.message, "No flow has the id `auth.logn`");

    // And a misspelt tag
    let error = library
        .selecting(&[id("auth.login")], &["smoek".to_owned()], None)
        .unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
}

#[test]
fn flows_that_cant_run_in_the_environment_are_skipped() {
    // Given flows restricted to environments, one only through its call
    // `pay.card` names no environment, but calls `auth.login`, which runs only in staging.
    let library = library(&[
        (
            "a.flow.yaml",
            flow_file("auth.login", &[], &["staging"], &[]),
        ),
        (
            "b.flow.yaml",
            flow_file("pay.card", &[], &[], &["auth.login"]),
        ),
        ("c.flow.yaml", flow_file("settings.open", &[], &[], &[])),
        (
            "d.flow.yaml",
            flow_file("admin.reset", &[], &["local", "staging"], &[]),
        ),
    ])
    .unwrap();

    // When / Then staging runs them all
    assert_eq!(
        selected(&library, &[], &[], Some("staging")),
        ["admin.reset", "auth.login", "pay.card", "settings.open"]
    );

    // And local skips those that need staging, saying why
    let local = library.selecting(&[], &[], Some("local")).unwrap();
    assert_eq!(ids(&local.flows), ["admin.reset", "settings.open"]);
    let skipped: Vec<&str> = local.skipped.iter().map(|r| r.flow.as_str()).collect();
    assert_eq!(skipped, ["auth.login", "pay.card"]);
    let descriptions: Vec<String> = local.skipped.iter().map(ToString::to_string).collect();
    assert_eq!(
        descriptions,
        [
            "it runs only in `staging`",
            "it calls `auth.login`, which runs only in `staging`",
        ]
    );

    // And no environment runs only unrestricted flows
    // Without an environment, only the flows that name none run.
    let none = library.selecting(&[], &[], None).unwrap();
    assert_eq!(ids(&none.flows), ["settings.open"]);
    assert_eq!(
        none.skipped.first().map(ToString::to_string).as_deref(),
        Some("it runs only in `local` and `staging`")
    );
}

#[test]
fn a_flow_named_by_id_that_cant_run_there_is_refused() {
    // Given flows that only run in staging
    let library = library(&[
        (
            "a.flow.yaml",
            flow_file("auth.login", &["pay"], &["staging"], &[]),
        ),
        (
            "b.flow.yaml",
            flow_file("pay.card", &["pay"], &[], &["auth.login"]),
        ),
    ])
    .unwrap();

    // When / Then naming one for prod is refused
    let error = library
        .selecting(&[id("pay.card")], &[], Some("prod"))
        .unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(
        error.message,
        "`pay.card` can't run in `prod`: it calls `auth.login`, which runs only in `staging`"
    );

    // And naming one without an environment
    let error = library
        .selecting(&[id("auth.login")], &[], None)
        .unwrap_err();
    assert_eq!(
        error.message,
        "`auth.login` can't run without an environment: it runs only in `staging`"
    );

    // But picked by tag, they're skipped instead
    assert_eq!(
        library
            .selecting(&[], &["pay".to_owned()], Some("prod"))
            .unwrap()
            .skipped
            .len(),
        2
    );
}

#[test]
fn calls_that_loop_are_followed_once() {
    // Given `a` and `b` calling each other (the runner refuses the loop)
    let library = library(&[
        ("a.flow.yaml", flow_file("a", &[], &[], &["b"])),
        ("b.flow.yaml", flow_file("b", &[], &[], &["a", "c"])),
        ("c.flow.yaml", flow_file("c", &[], &["staging"], &[])),
    ])
    .unwrap();

    // When / Then a restriction is found through the loop
    let a = library.flow(&id("a")).unwrap();
    assert_eq!(library.restriction(a, Some("staging")), None);
    assert_eq!(
        library
            .restriction(a, Some("prod"))
            .map(|restriction| restriction.restricted_by),
        Some(id("c"))
    );

    // And each reachable flow is listed once
    assert_eq!(
        ids(&library.reachable(&[library.flow(&id("b")).unwrap().clone()])),
        ["a", "b", "c"]
    );
    assert_eq!(
        ids(&library.reachable(&[library.flow(&id("c")).unwrap().clone()])),
        ["c"]
    );
}

#[test]
fn a_flow_is_saved_in_its_own_file_or_the_one_its_id_implies() {
    // Given a flow in a file its id doesn't imply
    let library = library(&[("login.flow.yaml", flow_file("auth.login", &[], &[], &[]))]).unwrap();
    let cases = [
        (
            "a new flow",
            flow_file("pay.card", &[], &[], &["auth.login"]),
            "pay/card.flow.yaml",
        ),
        (
            "a one-segment id",
            flow_file("smoke", &[], &[], &[]),
            "smoke.flow.yaml",
        ),
        (
            "an existing flow",
            flow_file("auth.login", &["smoke"], &[], &[]),
            "login.flow.yaml",
        ),
    ];
    for (name, text, expected) in cases {
        let flow = Flow::parse(&text, None).unwrap();

        // When it's saved
        let (saved, path) = library.saving(flow.clone()).unwrap();

        // Then the set holds it at that path
        assert_eq!(path, expected, "{name}");
        assert_eq!(saved.path(&flow.id), Some(expected), "{name}");
        assert_eq!(saved.flow(&flow.id).unwrap(), &flow, "{name}");
    }
}

#[test]
fn a_save_that_would_break_the_set_is_refused() {
    // Given another flow where `auth.login` would go
    let library = library(&[(
        "auth/login.flow.yaml",
        flow_file("auth.other", &[], &[], &[]),
    )])
    .unwrap();

    // When / Then saving over it is refused
    let error = library
        .saving(Flow::parse(&flow_file("auth.login", &[], &[], &[]), None).unwrap())
        .unwrap_err();
    assert_eq!(
        error.message,
        "Can't save `auth.login` at auth/login.flow.yaml: the flow `auth.other` is there"
    );

    // And so is a call to a flow that isn't there
    let error = library
        .saving(Flow::parse(&flow_file("pay.card", &[], &[], &["auth.login"]), None).unwrap())
        .unwrap_err();
    assert_eq!(
        error.message,
        "pay/card.flow.yaml:12:12: step c1: `runFlow` calls `auth.login`, and no flow has that id"
    );
}

/// A valid flow file: a `hideKeyboard` step, then a `runFlow` step (`c1`, `c2`, …) per call.
/// With no tags, the first call's `ref` is on line 11, column 21.
fn flow_file(id: &str, tags: &[&str], env: &[&str], calls: &[&str]) -> String {
    let mut lines = vec![
        "crampet: 0".to_owned(),
        format!("id: {id}"),
        "name: Name".to_owned(),
        "intent: Intent".to_owned(),
    ];
    if !tags.is_empty() {
        lines.push(format!("tags: [{}]", tags.join(", ")));
    }
    if !env.is_empty() {
        lines.push(format!("env: [{}]", env.join(", ")));
    }
    lines.extend(
        [
            "steps:",
            "  - id: s1",
            "    intent: Hide it",
            "    hideKeyboard: {}",
        ]
        .map(str::to_owned),
    );
    for (index, call) in calls.iter().enumerate() {
        lines.push(format!("  - id: c{}", index + 1));
        lines.push("    intent: Call it".to_owned());
        lines.push(format!("    runFlow: {{ ref: {call} }}"));
    }
    lines.join("\n") + "\n"
}
