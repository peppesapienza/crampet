//! The dependency rule (AGENTS.md boundaries 2, 3, 10 and 11, docs/13-rust-rebuild.md §4),
//! checked on the crate graph `cargo metadata` reports. It replaces `scripts/check-linux-imports.sh`:
//! the test in `tests/` runs with `cargo nextest run --workspace` on every OS.
//!
//! Two tables say what's allowed. [`CRATES`] classifies every crate of the crate map, built or
//! not, and lists the workspace crates it may use: the Swift module graph
//! (`packages/core/Package.swift`, `apps/cli`, `packages/ui`), plus `primitives` for everyone. A
//! crate that isn't in it fails until it's classified. [`Kind`] says, per kind, which kinds it
//! may depend on and which third-party crates; [`EXCLUSIVE`] keeps a library to the one crate
//! that wraps it (ADR-0013's rule for YAML, and the like).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What a crate is, which decides what it may depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// What every context shares: `primitives`, `yaml`.
    Shared,
    /// Child processes and the loopback server: used only by adapters (ADR-0011).
    Infrastructure,
    /// Wire types both sides of an API share: `driver-api`.
    PublishedLanguage,
    /// The bounded contexts: pure, on every OS (boundary 10).
    Domain,
    /// Implements the contexts' ports with an OS, a process, a file or a network.
    Adapter,
    /// `engine`, the one crate that composes adapters.
    Application,
    /// The CLI, the app and its UI crates: no business logic (boundary 1).
    App,
    /// Fakes shared by tests: only ever a dev-dependency.
    TestSupport,
    /// Checks on the workspace itself, like this crate.
    Tooling,
}

/// Third-party crates a kind may use; `None` is any (the ADR-0018 table is the review's job).
const PURE: &[&str] = &[
    "serde",
    "serde_json",
    "thiserror",
    "uuid",
    "tokio",
    "async-trait",
    "trait-variant",
    // Pure text utilities the domain needs for parity (ADR-0018): Swift Regex in flows' text
    // assertions, grapheme counting for the agent view's cut, Swift's canonical `==` in the
    // selector matcher.
    "fancy-regex",
    "unicode-normalization",
    "unicode-segmentation",
];

impl Kind {
    fn may_use_kind(self, other: Kind) -> bool {
        use Kind::{Adapter, App, Application, Domain, Infrastructure, PublishedLanguage, Shared};
        match self {
            Shared | Infrastructure | PublishedLanguage => other == Shared,
            Domain => matches!(other, Shared | Domain),
            Adapter => matches!(
                other,
                Shared | Domain | Infrastructure | PublishedLanguage | Adapter
            ),
            Application => {
                matches!(
                    other,
                    Shared | Domain | Infrastructure | PublishedLanguage | Adapter
                )
            }
            App => matches!(other, Shared | Domain | Application | App),
            Kind::TestSupport => !matches!(other, Application | App | Kind::Tooling),
            Kind::Tooling => false,
        }
    }

    fn third_party(self) -> Option<&'static [&'static str]> {
        match self {
            Kind::Shared | Kind::Domain | Kind::PublishedLanguage => Some(PURE),
            _ => None,
        }
    }
}

/// A crate of the crate map (13 §4, §6), by folder: its kind and the workspace crates it may
/// use as normal dependencies.
#[derive(Debug)]
pub struct Rule {
    pub folder: &'static str,
    pub kind: Kind,
    pub may_use: &'static [&'static str],
}

const fn rule(folder: &'static str, kind: Kind, may_use: &'static [&'static str]) -> Rule {
    Rule {
        folder,
        kind,
        may_use,
    }
}

use Kind::{Adapter, App, Application, Domain, Infrastructure, PublishedLanguage, Shared, Tooling};

/// Every crate, built or planned. `primitives` is implied for all but itself.
pub const CRATES: &[Rule] = &[
    rule("primitives", Shared, &[]),
    rule("yaml", Shared, &[]),
    rule("processes", Infrastructure, &[]),
    rule("http", Infrastructure, &[]),
    rule("driver-api", PublishedLanguage, &[]),
    // Domain contexts. Only Flows and Projects read YAML (ADR-0013).
    rule("flows", Domain, &["yaml"]),
    rule("projects", Domain, &["yaml"]),
    rule("device", Domain, &[]),
    rule("execution", Domain, &["flows", "device"]),
    rule("authoring", Domain, &["flows", "device", "execution"]),
    rule("healing", Domain, &["flows", "device", "execution"]),
    // Adapters. Only the device adapters reach a driver (boundary 2); `agents` never uses
    // `agent-tools` (boundary 3).
    rule("driver-client", Adapter, &["device", "driver-api", "http"]),
    rule(
        "device-ios",
        Adapter,
        &[
            "processes",
            "projects",
            "device",
            "driver-api",
            "driver-client",
        ],
    ),
    rule(
        "device-android",
        Adapter,
        &[
            "processes",
            "projects",
            "device",
            "driver-api",
            "driver-client",
        ],
    ),
    rule(
        "agents",
        Adapter,
        &["processes", "flows", "device", "authoring", "healing"],
    ),
    rule("agent-tools", Adapter, &["device", "projects", "http"]),
    rule(
        "persistence",
        Adapter,
        &["flows", "device", "execution", "healing", "projects"],
    ),
    rule("secrets", Adapter, &["projects"]),
    rule(
        "engine",
        Application,
        &[
            "driver-api",
            "projects",
            "device",
            "flows",
            "execution",
            "authoring",
            "healing",
            "processes",
            "http",
            "driver-client",
            "device-ios",
            "device-android",
            "agents",
            "agent-tools",
            "persistence",
            "secrets",
        ],
    ),
    // The CLI and the app link `engine` and read the domain's value types.
    rule(
        "cli",
        App,
        &["projects", "device", "flows", "execution", "engine"],
    ),
    rule(
        "workspace",
        App,
        &["device", "engine", "execution", "flows", "projects"],
    ),
    rule("design-system", App, &[]),
    // The design system's and the agent feed's components and the screens in a window, in place
    // of SwiftUI's previews (R-O6).
    rule(
        "gallery",
        App,
        &["agent-feed", "design-system", "features", "workspace"],
    ),
    rule("agent-feed", App, &["design-system"]),
    // The screens read the domain's value types, as the CLI does.
    rule(
        "features",
        App,
        &[
            "agent-feed",
            "design-system",
            "workspace",
            "device",
            "engine",
            "execution",
            "flows",
            "projects",
        ],
    ),
    rule(
        "app",
        App,
        &[
            "engine",
            "projects",
            "device",
            "flows",
            "execution",
            "features",
            "workspace",
            "design-system",
        ],
    ),
    rule("architecture", Tooling, &[]),
    rule("parity", Tooling, &[]),
];

/// Libraries only one crate (or a few) may use, so the rest stay off them.
pub const EXCLUSIVE: &[(&str, &[&str])] = &[
    ("saphyr-parser", &["yaml"]),
    // `parity` reads the machine store's index to compare a soak's runs with the baseline's.
    ("rusqlite", &["persistence", "parity"]),
    ("rmcp", &["agent-tools"]),
    ("clap", &["cli"]),
    (
        "gpui",
        &["design-system", "agent-feed", "features", "app", "gallery"],
    ),
    // The window and the OS: only the binaries open one.
    ("gpui_platform", &["app", "gallery"]),
    (
        "gpui-component",
        &["design-system", "agent-feed", "features", "app"],
    ),
];

/// The only files that may lower `unsafe_code`, under `crates/` (D78): the FFI modules. Adding one
/// is a decision, not a fix for this check.
pub const UNSAFE_ALLOWED: &[&str] = &[
    "app/src/quick_look/ffi.rs",
    "persistence/src/index/ffi.rs",
    "processes/src/ffi.rs",
];

const PREFIX: &str = "crampet-";
const TEST_SUPPORT: &str = "-test-support";

/// A workspace crate and what it depends on.
#[derive(Debug, Clone)]
pub struct Package {
    pub name: String,
    pub dependencies: Vec<Dependency>,
}

#[derive(Debug, Clone)]
pub struct Dependency {
    pub name: String,
    /// A dev-dependency: only tests see it.
    pub dev: bool,
}

/// How a crate is classified: `crampet-<folder>` in [`CRATES`], or `crampet-<x>-test-support`.
fn classify(name: &str) -> Option<(Kind, &'static [&'static str])> {
    let folder = name.strip_prefix(PREFIX)?;
    if let Some(tested) = folder.strip_suffix(TEST_SUPPORT) {
        return CRATES
            .iter()
            .any(|r| r.folder == tested)
            .then_some((Kind::TestSupport, &[]));
    }
    CRATES
        .iter()
        .find(|r| r.folder == folder)
        .map(|r| (r.kind, r.may_use))
}

/// Every way `packages` break the rule, one line each; empty when they keep it.
pub fn violations(packages: &[Package]) -> Vec<String> {
    let workspace: BTreeSet<&str> = packages.iter().map(|p| p.name.as_str()).collect();
    let mut found = Vec::new();
    for package in packages {
        let name = package.name.as_str();
        let Some((kind, may_use)) = classify(name) else {
            found.push(format!(
                "{name} isn't classified: add it to CRATES in crates/architecture with its kind"
            ));
            continue;
        };
        let folder = &name[PREFIX.len()..];
        for dependency in &package.dependencies {
            let dep = dependency.name.as_str();
            if workspace.contains(dep) {
                let Some((dep_kind, _)) = classify(dep) else {
                    continue;
                };
                let dep_folder = &dep[PREFIX.len()..];
                if dep_kind == Kind::TestSupport {
                    if !dependency.dev {
                        found.push(format!(
                            "{name} depends on {dep}: test support is only a dev-dependency"
                        ));
                    }
                    continue;
                }
                if dependency.dev {
                    continue;
                }
                let listed = (dep_folder == "primitives" && folder != "primitives")
                    || may_use.contains(&dep_folder)
                    || kind == Kind::TestSupport;
                if !listed || !kind.may_use_kind(dep_kind) {
                    found.push(format!(
                        "{name} ({kind:?}) depends on {dep} ({dep_kind:?}), which the dependency \
                         rule doesn't allow"
                    ));
                }
            } else if !dependency.dev {
                if let Some(allowed) = kind.third_party()
                    && !allowed.contains(&dep)
                    && !EXCLUSIVE
                        .iter()
                        .any(|(lib, owners)| *lib == dep && owners.contains(&folder))
                {
                    found.push(format!(
                        "{name} ({kind:?}) depends on {dep}: a {kind:?} crate may only use {}",
                        allowed.join(", ")
                    ));
                }
                if let Some((_, owners)) = EXCLUSIVE.iter().find(|(lib, _)| *lib == dep)
                    && !owners.contains(&folder)
                {
                    found.push(format!(
                        "{name} depends on {dep}, which only {} may use",
                        owners.join(", ")
                    ));
                }
            }
        }
    }
    found
}

/// The workspace's crates and their declared dependencies, from `cargo metadata`.
///
/// # Panics
/// When `cargo metadata` can't run or answers something that isn't its JSON.
pub fn workspace(manifest: &Path) -> Vec<Package> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--manifest-path",
        ])
        .arg(manifest)
        .output()
        .expect("cargo metadata runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).expect("metadata");
    let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_owned();
    metadata["packages"]
        .as_array()
        .expect("packages")
        .iter()
        .map(|package| Package {
            name: text(&package["name"]),
            dependencies: package["dependencies"]
                .as_array()
                .expect("dependencies")
                .iter()
                .map(|dependency| Dependency {
                    name: text(&dependency["name"]),
                    dev: dependency["kind"].as_str() == Some("dev"),
                })
                .collect(),
        })
        .collect()
}

/// Every way the crates under `crates` get around `unsafe_code = "deny"`, one line each: a source
/// file outside [`UNSAFE_ALLOWED`] that lowers the lint, or a manifest that doesn't inherit the
/// workspace's lints (rustc allows `unsafe` by default). The `// SAFETY:` comments are clippy's
/// `undocumented_unsafe_blocks`.
///
/// # Panics
/// When a folder or file under `crates` can't be read.
pub fn unsafe_violations(crates: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for folder in entries(crates) {
        let manifest = folder.join("Cargo.toml");
        if !manifest.is_file() {
            continue;
        }
        if !inherits_lints(&read(&manifest)) {
            found.push(format!(
                "{}: the crate needs `[lints] workspace = true`, which denies unsafe code",
                relative(crates, &manifest)
            ));
        }
        for file in rust_files(&folder) {
            let path = relative(crates, &file);
            if !UNSAFE_ALLOWED.contains(&path.as_str()) && lowers_unsafe_code(&read(&file)) {
                found.push(format!(
                    "{path} allows unsafe code, which only {} may (D78)",
                    UNSAFE_ALLOWED.join(" and ")
                ));
            }
        }
    }
    found
}

/// Whether `source` has `unsafe_code` in an `allow`, `expect` or `warn`, which all let it compile:
/// also in a list of lints, over several lines or inside a `cfg_attr`. Comment lines don't count.
pub fn lowers_unsafe_code(source: &str) -> bool {
    let code: String = source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .flat_map(str::chars)
        .filter(|character| !character.is_whitespace())
        .collect();
    code.match_indices("unsafe_code").any(|(at, _)| {
        let before = &code[..at];
        // The `(` the lint's list opened with: only other lints' names come between.
        let list = before.trim_end_matches(|c: char| c.is_alphanumeric() || "_:,".contains(c));
        ["allow(", "expect(", "warn("]
            .iter()
            .any(|level| list.ends_with(level))
    })
}

fn inherits_lints(manifest: &str) -> bool {
    let mut lines = manifest.lines().map(str::trim);
    lines.any(|line| line == "[lints]")
        && lines
            .take_while(|line| !line.starts_with('['))
            .any(|line| line.replace(' ', "") == "workspace=true")
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(folder)
        .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
        .map(|entry| entry.expect("a folder entry").path())
        .collect();
    entries.sort();
    entries
}

fn rust_files(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for path in entries(folder) {
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "target") {
                files.extend(rust_files(&path));
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    files
}

fn read(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
}

/// `file` under `root`, with `/` on every OS.
fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
