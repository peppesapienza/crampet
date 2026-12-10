//! The CLI cases: `parity_help_cases`, `parity_run_case` and `parity_capture_cli`. A case is
//! `name<TAB>arguments`; in the arguments, `@FIXTURE` is the sample app's folder and `@TMP` the
//! case's scratch folder, where it runs.

use std::path::Path;
use std::time::Duration;

use crate::Layout;
use crate::normalise::Normaliser;
use crate::process;

/// A guard, not an expected time.
const TIMEOUT: Duration = Duration::from_secs(60);

/// One line of `cases.tsv`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    pub name: String,
    pub args: String,
}

impl Case {
    /// The cases in a `cases.tsv`, as `read -r name args` splits each line.
    pub fn parse_all(text: &str) -> Vec<Self> {
        text.lines()
            .map(|line| {
                let (name, args) = line.split_once('\t').unwrap_or((line, ""));
                Self {
                    name: name.to_owned(),
                    args: args.to_owned(),
                }
            })
            .collect()
    }

    /// Why this host can't give the baseline's output for the case, if it can't. The fixture is
    /// an iOS app: `inspect` reads it with Xcode, and `run` checks the host can run it before the
    /// environment or the flow, as the Swift build's `startRun` does, so off macOS all three
    /// answer that iOS needs a Mac (D73).
    pub fn host_dependency(&self) -> Option<&'static str> {
        const NEEDS_A_MAC: [&str; 3] = ["inspect-fixture", "run-unknown-env", "run-unknown-flow"];
        (!cfg!(target_os = "macos") && NEEDS_A_MAC.contains(&self.name.as_str()))
            .then_some("needs a macOS host: the fixture is an iOS app")
    }

    /// The `cases.tsv` line.
    pub fn line(&self) -> String {
        format!("{}\t{}", self.name, self.args)
    }

    /// Runs the case with `cli` and returns its record: the command, exit code, stdout and stderr,
    /// normalised.
    pub fn run(&self, cli: &Path, layout: &Layout) -> std::io::Result<String> {
        let tmp = process::scratch_folder()?;
        let scratch = process::scratch_folder()?;
        let args = self
            .args
            .replace("@FIXTURE", &layout.fixture().to_string_lossy())
            .replace("@TMP", &tmp.to_string_lossy());
        // Split on whitespace on purpose: no case argument holds a space.
        let args: Vec<&str> = args.split_whitespace().collect();
        let output = process::run(cli, &args, &tmp, &scratch, TIMEOUT);
        let record = output.map(|output| {
            let mut record = format!(
                "$ crampet {}\nexit: {}\n--- stdout\n",
                self.args, output.code
            );
            record.push_str(&String::from_utf8_lossy(&output.stdout));
            record.push_str("--- stderr\n");
            record.push_str(&String::from_utf8_lossy(&output.stderr));
            Normaliser::new(&layout.root).with_tmp(&tmp).apply(&record)
        });
        std::fs::remove_dir_all(&tmp)?;
        std::fs::remove_dir_all(&scratch)?;
        record
    }
}

/// `help-<path><TAB><path> --help` for the root and every subcommand, found by walking each help
/// page's SUBCOMMANDS section breadth first.
pub fn help_cases(cli: &Path) -> std::io::Result<Vec<Case>> {
    let mut cases = Vec::new();
    let mut queue = std::collections::VecDeque::from([Vec::<String>::new()]);
    let scratch = process::scratch_folder()?;
    while let Some(path) = queue.pop_front() {
        let joined = path.join(" ");
        cases.push(Case {
            name: if path.is_empty() {
                "help".to_owned()
            } else {
                format!("help-{}", path.join("-"))
            },
            args: if path.is_empty() {
                "--help".to_owned()
            } else {
                format!("{joined} --help")
            },
        });
        let mut args: Vec<&str> = path.iter().map(String::as_str).collect();
        args.push("--help");
        let cwd = std::env::current_dir()?;
        let output = process::run(cli, &args, &cwd, &scratch, TIMEOUT)?;
        for sub in subcommands(&String::from_utf8_lossy(&output.stdout)) {
            let mut next = path.clone();
            next.push(sub);
            queue.push_back(next);
        }
    }
    std::fs::remove_dir_all(&scratch)?;
    Ok(cases)
}

/// The subcommands a help page lists, as `lib.sh`'s awk reads them: the first word of each line
/// indented two spaces and starting with a lowercase letter, after `SUBCOMMANDS:` and up to the
/// next unindented line.
pub fn subcommands(help: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut on = false;
    for line in help.lines() {
        if line.starts_with("SUBCOMMANDS:") {
            on = true;
            continue;
        }
        if on
            && let Some(rest) = line.strip_prefix("  ")
            && rest.starts_with(|c: char| c.is_ascii_lowercase())
        {
            found.extend(line.split_whitespace().next().map(str::to_owned));
        }
        if on && line.starts_with(|c: char| c != ' ') {
            on = false;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_subcommands_section() {
        let help = "OVERVIEW: x\n\nUSAGE: crampet <subcommand>\n\nSUBCOMMANDS:\n  \
                    init                    Set up.\n  run (default)  Run.\n    \
                    nested  no\n  Upper  no\n\n  see  after a blank line\nOPTIONS:\n  \
                    later  no\n";
        assert_eq!(subcommands(help), ["init", "run", "see"]);
    }

    #[test]
    fn only_the_fixtures_ios_cases_need_a_mac() {
        let case = |name: &str| Case {
            name: name.to_owned(),
            args: String::new(),
        };
        let needs_a_mac = !cfg!(target_os = "macos");
        assert_eq!(
            case("inspect-fixture").host_dependency().is_some(),
            needs_a_mac
        );
        assert_eq!(
            case("run-unknown-env").host_dependency().is_some(),
            needs_a_mac
        );
        assert_eq!(case("env-list-fixture").host_dependency(), None);
        assert_eq!(case("help").host_dependency(), None);
    }

    #[test]
    fn parses_case_lines() {
        let cases = Case::parse_all("help\t--help\nversion\t--version\nbare\n");
        assert_eq!(cases[1].line(), "version\t--version");
        assert_eq!(cases[2].args, "");
    }
}
