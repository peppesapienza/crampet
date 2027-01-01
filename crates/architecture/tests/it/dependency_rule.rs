//! The workspace keeps the dependency rule, and the rule catches what it should on made-up graphs,
//! so an edit to the table that loosens it shows up here.

use std::path::Path;

use crampet_architecture::{Dependency, Package, violations, workspace};

#[test]
fn the_workspace_keeps_the_dependency_rule() {
    // Given the workspace's manifest
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let packages = workspace(&manifest);
    assert!(
        packages.iter().any(|p| p.name == "crampet-primitives"),
        "{packages:?}"
    );

    // When its crate graph is checked
    let found = violations(&packages);

    // Then it keeps the dependency rule
    assert!(
        found.is_empty(),
        "the crate graph breaks the dependency rule:\n{}",
        found.join("\n")
    );
}

fn package(name: &str, deps: &[&str], dev: &[&str]) -> Package {
    let dependency = |dev: bool| {
        move |name: &&str| Dependency {
            name: (*name).to_owned(),
            dev,
        }
    };
    Package {
        name: name.to_owned(),
        dependencies: deps
            .iter()
            .map(dependency(false))
            .chain(dev.iter().map(dependency(true)))
            .collect(),
    }
}

/// A graph of the planned crates that keeps the rule, plus `extra`.
fn graph(extra: Package) -> Vec<Package> {
    vec![
        package("crampet-primitives", &["serde", "uuid"], &["serde_json"]),
        package(
            "crampet-yaml",
            &["crampet-primitives", "saphyr-parser"],
            &[],
        ),
        package(
            "crampet-flows",
            &["crampet-primitives", "crampet-yaml", "serde"],
            &[],
        ),
        package(
            "crampet-device",
            &["crampet-primitives"],
            &["crampet-device-test-support"],
        ),
        package("crampet-device-test-support", &["crampet-device"], &[]),
        package(
            "crampet-execution",
            &["crampet-flows", "crampet-device"],
            &["crampet-projects"],
        ),
        package("crampet-projects", &["crampet-yaml"], &[]),
        package("crampet-persistence", &["crampet-flows", "rusqlite"], &[]),
        package(
            "crampet-engine",
            &["crampet-persistence", "crampet-flows", "tokio"],
            &[],
        ),
        package("crampet-cli", &["crampet-engine", "clap"], &[]),
        package("crampet-agent-tools", &["crampet-device", "rmcp"], &[]),
        package(
            "crampet-device-ios",
            &["crampet-device", "crampet-projects"],
            &[],
        ),
        extra,
    ]
}

fn refused(extra: Package) -> Vec<String> {
    violations(&graph(extra))
}

/// Asserts that `extra` breaks the rule exactly once in the planned graph.
#[track_caller]
fn assert_refused(extra: Package) {
    let name = extra.name.clone();
    assert_eq!(refused(extra).len(), 1, "{name} should break the rule once");
}

#[test]
fn a_graph_that_keeps_the_rule_passes() {
    // Given an extra crate that keeps the rule
    let extra = package("crampet-secrets", &["crampet-projects"], &[]);

    // When / Then the graph still passes
    assert_eq!(refused(extra), Vec::<String>::new());
}

#[test]
fn an_unknown_crate_fails_until_it_is_classified() {
    // When / Then an unknown crate is refused
    assert_eq!(refused(package("crampet-gadgets", &[], &[])).len(), 1);
}

#[test]
fn primitives_uses_no_workspace_crate() {
    // Given primitives depending on a workspace crate
    let packages = [
        package("crampet-primitives", &["crampet-yaml"], &[]),
        package("crampet-yaml", &[], &[]),
    ];

    // When / Then it is refused once
    assert_eq!(violations(&packages).len(), 1);
}

#[test]
fn a_domain_crate_uses_only_its_listed_contexts_and_pure_libraries() {
    // When / Then each forbidden dependency of a domain crate is refused
    for (name, deps) in [
        ("crampet-healing", &["crampet-persistence"][..]),
        ("crampet-device", &["crampet-yaml"]),
        ("crampet-authoring", &["crampet-flows", "reqwest"]),
        ("crampet-device", &["crampet-flows"]),
    ] {
        assert_refused(package(name, deps, &[]));
    }
}

#[test]
fn only_engine_depends_on_adapters() {
    // When / Then each adapter that a non-engine crate uses is refused
    for (name, deps) in [
        ("crampet-cli", &["crampet-persistence"][..]),
        ("crampet-agents", &["crampet-agent-tools"]),
        ("crampet-execution", &["crampet-device-ios"]),
    ] {
        assert_refused(package(name, deps, &[]));
    }
}

#[test]
fn a_library_stays_with_the_crate_that_wraps_it() {
    // When / Then a library used outside its own crate is refused
    assert_refused(package("crampet-secrets", &["saphyr-parser"], &[]));
    assert_refused(package("crampet-engine", &["rusqlite"], &[]));
}

#[test]
fn test_support_is_only_a_dev_dependency() {
    // Given a crate with test support as a dependency
    let dev_only = package(
        "crampet-secrets",
        &["crampet-projects"],
        &["crampet-device-test-support"],
    );

    // When / Then a normal dependency is refused and a dev one is allowed
    assert_refused(package(
        "crampet-secrets",
        &["crampet-device-test-support"],
        &[],
    ));
    assert_eq!(refused(dev_only), Vec::<String>::new());
}

/// `extra`'s violations in a graph that has the infrastructure crates, so they're judged as
/// workspace crates and not as third-party libraries.
fn refused_with_infrastructure(extra: Package) -> Vec<String> {
    let mut packages = graph(extra);
    packages.push(package("crampet-processes", &["tokio"], &[]));
    packages.push(package("crampet-http", &["axum"], &[]));
    violations(&packages)
}

#[test]
fn only_adapters_and_engine_use_processes_and_http() {
    // When / Then each process and HTTP user is refused, and the allowed ones pass
    for (name, dependency) in [
        ("crampet-execution", "crampet-processes"),
        ("crampet-device", "crampet-http"),
        ("crampet-cli", "crampet-processes"),
        ("crampet-workspace", "crampet-http"),
        ("crampet-processes", "crampet-flows"),
    ] {
        let found = refused_with_infrastructure(package(name, &[dependency], &[]));
        assert_eq!(found.len(), 1, "{name} → {dependency}: {found:?}");
        assert!(found[0].contains("dependency rule"), "{found:?}");
    }
    // These keep it.
    for (name, dependency) in [
        ("crampet-device-ios", "crampet-processes"),
        ("crampet-agent-tools", "crampet-http"),
        ("crampet-engine", "crampet-processes"),
    ] {
        let found = refused_with_infrastructure(package(name, &[dependency], &[]));
        assert_eq!(found, Vec::<String>::new(), "{name} → {dependency}");
    }
}
