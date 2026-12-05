//! Ported from `FlowLibraryTests`.

use std::collections::BTreeMap;

use crampet_flows::{Flow, FlowFilePath, FlowLibrary};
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
fn indexes_flows_by_their_ids_wherever_their_files_are() {
    let library = library(&[
        (
            "pay/card.flow.yaml",
            flow_file("pay.single-use-card", &[], &[], &["auth.login"]),
        ),
        ("login.flow.yaml", flow_file("auth.login", &[], &[], &[])),
    ])
    .unwrap();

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
    assert!(library.flow(&id("auth.logout")).is_err());
}

#[test]
fn refuses_two_flows_with_one_id() {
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
    assert_eq!(error.code, Code::FlowInvalid);
    assert_eq!(
        error.message,
        "auth/login.flow.yaml, old/login.flow.yaml all have the id `auth.login`"
    );
}

#[test]
fn refuses_a_run_flow_to_a_missing_flow_with_its_line_and_step() {
    let error = library(&[(
        "pay/card.flow.yaml",
        flow_file("pay.card", &[], &[], &["auth.login"]),
    )])
    .unwrap_err();
    assert_eq!(error.code, Code::FlowInvalid);
    assert_eq!(
        error.message,
        "pay/card.flow.yaml:11:21: step c1: `runFlow` calls `auth.login`, and no flow has that id"
    );
}

#[test]
fn reports_every_problem_at_once() {
    let error = library(&[
        ("a.flow.yaml", flow_file("a", &[], &[], &[])),
        ("b.flow.yaml", flow_file("a", &[], &[], &[])),
        ("c.flow.yaml", "crampet: 0\nid: c\n".to_owned()),
        // Calls the flow that doesn't read: reported once, by c.flow.yaml.
        ("d.flow.yaml", flow_file("d", &[], &[], &["c"])),
    ])
    .unwrap_err();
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
fn reads_an_empty_project() {
    assert_eq!(
        FlowLibrary::from_files(&BTreeMap::new()).unwrap().flows,
        [] as [crampet_flows::Flow; 0]
    );
}

#[test]
fn selects_by_id_or_tag() {
    let library = library(&[
        (
            "a.flow.yaml",
            flow_file("auth.login", &["smoke", "auth"], &[], &[]),
        ),
        ("b.flow.yaml", flow_file("pay.card", &["pay"], &[], &[])),
        ("c.flow.yaml", flow_file("settings.open", &[], &[], &[])),
    ])
    .unwrap();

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
fn refuses_a_selection_of_nothing() {
    let library =
        library(&[("a.flow.yaml", flow_file("auth.login", &["smoke"], &[], &[]))]).unwrap();

    let error = library
        .selecting(&[id("auth.logn")], &[], None)
        .unwrap_err();
    assert_eq!(error.message, "No flow has the id `auth.logn`");
    let error = library
        .selecting(&[id("auth.login")], &["smoek".to_owned()], None)
        .unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
}

#[test]
fn selects_the_flows_that_run_in_the_environment() {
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

    assert_eq!(
        selected(&library, &[], &[], Some("staging")),
        ["admin.reset", "auth.login", "pay.card", "settings.open"]
    );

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

    // Without an environment, only the flows that name none run.
    let none = library.selecting(&[], &[], None).unwrap();
    assert_eq!(ids(&none.flows), ["settings.open"]);
    assert_eq!(
        none.skipped.first().map(ToString::to_string).as_deref(),
        Some("it runs only in `local` and `staging`")
    );
}

#[test]
fn refuses_a_flow_named_by_id_that_cant_run_in_the_environment() {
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

    let error = library
        .selecting(&[id("pay.card")], &[], Some("prod"))
        .unwrap_err();
    assert_eq!(error.code, Code::InvalidArguments);
    assert_eq!(
        error.message,
        "`pay.card` can't run in `prod`: it calls `auth.login`, which runs only in `staging`"
    );
    let error = library
        .selecting(&[id("auth.login")], &[], None)
        .unwrap_err();
    assert_eq!(
        error.message,
        "`auth.login` can't run without an environment: it runs only in `staging`"
    );
    // Picked by tag, they're skipped instead.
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
fn follows_calls_only_once_each() {
    // `a` and `b` call each other: the runner refuses the loop when it gets there.
    let library = library(&[
        ("a.flow.yaml", flow_file("a", &[], &[], &["b"])),
        ("b.flow.yaml", flow_file("b", &[], &[], &["a", "c"])),
        ("c.flow.yaml", flow_file("c", &[], &["staging"], &[])),
    ])
    .unwrap();

    let a = library.flow(&id("a")).unwrap();
    assert_eq!(library.restriction(a, Some("staging")), None);
    assert_eq!(
        library
            .restriction(a, Some("prod"))
            .map(|restriction| restriction.restricted_by),
        Some(id("c"))
    );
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
fn saves_a_new_flow_at_the_path_its_id_implies() {
    let library = library(&[("login.flow.yaml", flow_file("auth.login", &[], &[], &[]))]).unwrap();
    let card = Flow::parse(&flow_file("pay.card", &[], &[], &["auth.login"]), None).unwrap();

    let (saved, path) = library.saving(card).unwrap();

    assert_eq!(path, "pay/card.flow.yaml");
    assert_eq!(ids(&saved.flows), ["auth.login", "pay.card"]);
    assert_eq!(saved.path(&id("pay.card")), Some("pay/card.flow.yaml"));
}

#[test]
fn saves_a_flow_over_its_own_file() {
    let library = library(&[("login.flow.yaml", flow_file("auth.login", &[], &[], &[]))]).unwrap();
    let login = Flow::parse(&flow_file("auth.login", &["smoke"], &[], &[]), None).unwrap();

    let (saved, path) = library.saving(login).unwrap();

    assert_eq!(path, "login.flow.yaml");
    assert_eq!(saved.flow(&id("auth.login")).unwrap().tags, ["smoke"]);
}

#[test]
fn refuses_a_save_that_breaks_the_set() {
    let library = library(&[(
        "auth/login.flow.yaml",
        flow_file("auth.other", &[], &[], &[]),
    )])
    .unwrap();

    let error = library
        .saving(Flow::parse(&flow_file("auth.login", &[], &[], &[]), None).unwrap())
        .unwrap_err();
    assert_eq!(
        error.message,
        "Can't save `auth.login` at auth/login.flow.yaml: the flow `auth.other` is there"
    );
    let error = library
        .saving(Flow::parse(&flow_file("pay.card", &[], &[], &["auth.login"]), None).unwrap())
        .unwrap_err();
    assert_eq!(
        error.message,
        "pay/card.flow.yaml:12:12: step c1: `runFlow` calls `auth.login`, and no flow has that id"
    );
}

#[test]
fn implies_a_path_from_an_id() {
    assert_eq!(id("auth.login").file_path(), "auth/login.flow.yaml");
    assert_eq!(id("smoke").file_path(), "smoke.flow.yaml");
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
