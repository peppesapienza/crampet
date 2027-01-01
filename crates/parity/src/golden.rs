//! `parity_golden`: the tracked golden files with their SHA-256, as `golden.tsv` lists them.

use std::fmt::Write as _;
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::Layout;

/// The folders `git ls-files` lists.
const TRACKED: &[&str] = &["fixtures", "crates/agents/prompts", "contracts"];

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
    } else if glob("fixtures/recordings/", "/events.ndjson") {
        Some("session")
    } else if path.starts_with("fixtures/recordings/") {
        Some("evidence")
    } else if path.starts_with("crates/agents/prompts/") {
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
    fn a_path_is_categorised_as_the_bash_globs_do() {
        // Given paths with the category each belongs to, `None` for the ones left out

        // When / Then each path is categorised as the bash globs do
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
                "fixtures/recordings/sessions/x/events.ndjson",
                Some("session"),
            ),
            (
                "fixtures/recordings/sessions/x/frames/001.jpg",
                Some("evidence"),
            ),
            ("crates/agents/prompts/planner.md", Some("prompt")),
        ] {
            assert_eq!(category(path), expected, "{path}");
        }
    }

    #[test]
    fn a_hash_is_written_in_lowercase_hex() {
        // When / Then the hash is lowercase hex
        assert_eq!(
            hex(&Sha256::digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
