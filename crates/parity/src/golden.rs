//! `parity_golden`: the tracked golden files with their SHA-256, as `golden.tsv` lists them.

use std::fmt::Write as _;
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::Layout;

/// The folders `git ls-files` lists.
const TRACKED: &[&str] = &[
    "fixtures",
    "packages/ui/Fixtures",
    "packages/core/Sources/Agents/Prompts",
    "contracts",
];

/// A tracked file's category, or `None` when it isn't a golden file. Bash's `case` globs, whose
/// `*` crosses `/`.
pub fn category(path: &str) -> Option<&'static str> {
    let glob = |prefix: &str, suffix: &str| {
        path.len() >= prefix.len() + suffix.len()
            && path.starts_with(prefix)
            && path.ends_with(suffix)
    };
    if path.starts_with("contracts/baseline/") {
        None
    } else if path.starts_with("contracts/") {
        Some("contract")
    } else if glob("fixtures/", ".flow.yaml") {
        Some("flow")
    } else if glob("fixtures/", "/.crampet/crampet.yaml")
        || glob("fixtures/", "/.crampet/.gitignore")
    {
        Some("config")
    } else if glob("packages/ui/Fixtures/", "/events.ndjson") {
        Some("session")
    } else if path.starts_with("packages/ui/Fixtures/") {
        Some("evidence")
    } else if path.starts_with("packages/core/Sources/Agents/Prompts/") {
        Some("prompt")
    } else {
        None
    }
}

/// `golden.tsv`: `category<TAB>path<TAB>sha256` under a header, sorted by category then path,
/// bytewise. Only tracked files count: a local env file or a run's leftovers never do.
pub fn golden(layout: &Layout) -> Result<String, String> {
    let output = Command::new("git")
        .args(["ls-files", "-z", "--"])
        .args(TRACKED)
        .current_dir(&layout.root)
        .output()
        .map_err(|error| format!("can't run git: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let listed = String::from_utf8_lossy(&output.stdout).into_owned();
    let mut rows = Vec::new();
    for path in listed.split('\0').filter(|path| !path.is_empty()) {
        let Some(category) = category(path) else {
            continue;
        };
        let bytes = std::fs::read(layout.root.join(path))
            .map_err(|error| format!("can't read {path}: {error}"))?;
        rows.push((category, path.to_owned(), hex(&Sha256::digest(bytes))));
    }
    rows.sort_by(|a, b| (a.0, a.1.as_bytes()).cmp(&(b.0, b.1.as_bytes())));
    let mut text = "category\tpath\tsha256\n".to_owned();
    for (category, path, digest) in rows {
        let _ = writeln!(text, "{category}\t{path}\t{digest}");
    }
    Ok(text)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categorises_as_the_bash_globs_do() {
        for (path, expected) in [
            ("contracts/baseline/golden.tsv", None),
            ("contracts/driver/errors/TIMEOUT.json", Some("contract")),
            (
                "fixtures/sample-ios-app/.crampet/flows/auth/otp.flow.yaml",
                Some("flow"),
            ),
            (
                "fixtures/sample-ios-app/.crampet/crampet.yaml",
                Some("config"),
            ),
            (
                "fixtures/sample-ios-app/.crampet/.gitignore",
                Some("config"),
            ),
            ("fixtures/sample-ios-app/SampleApp/App.swift", None),
            (
                "packages/ui/Fixtures/sessions/x/events.ndjson",
                Some("session"),
            ),
            (
                "packages/ui/Fixtures/sessions/x/frames/001.jpg",
                Some("evidence"),
            ),
            (
                "packages/core/Sources/Agents/Prompts/planner.md",
                Some("prompt"),
            ),
        ] {
            assert_eq!(category(path), expected, "{path}");
        }
    }

    #[test]
    fn hashes_in_lowercase_hex() {
        assert_eq!(
            hex(&Sha256::digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
