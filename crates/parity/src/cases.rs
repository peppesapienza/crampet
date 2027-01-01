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

/// The fixture's project is in Xcode 27's format (`project.xcproj`, no `project.pbxproj`): an
/// older Xcode, as on a GitHub runner, can't open it.
const FIXTURE_XCODE: u32 = 27;

/// `Xcode 27.2`, the first line of `xcodebuild -version`, once per process.
fn installed_xcode() -> Option<String> {
    static XCODE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    XCODE
        .get_or_init(|| {
            let output = std::process::Command::new("xcrun")
                .args(["xcodebuild", "-version"])
                .output()
                .ok()
                .filter(|output| output.status.success())?;
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .map(str::to_owned)
        })
        .clone()
}

/// 27 for `Xcode 27.2`.
fn xcode_major(version: &str) -> Option<u32> {
    version
        .strip_prefix("Xcode ")?
        .split('.')
        .next()?
        .trim()
        .parse()
        .ok()
}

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
    /// environment or the flow, as `Engine::start_run` does, so off macOS all three answer that
    /// iOS needs a Mac (D73). On macOS, `inspect` needs an Xcode that reads the fixture's
    /// project.
    pub fn host_dependency(&self) -> Option<String> {
        const NEEDS_A_MAC: [&str; 3] = ["inspect-fixture", "run-unknown-env", "run-unknown-flow"];
        if !NEEDS_A_MAC.contains(&self.name.as_str()) {
            return None;
        }
        if !cfg!(target_os = "macos") {
            return Some("needs a macOS host: the fixture is an iOS app".to_owned());
        }
        if self.name != "inspect-fixture" {
            return None;
        }
        let xcode = installed_xcode();
        match xcode.as_deref().and_then(xcode_major) {
            Some(major) if major >= FIXTURE_XCODE => None,
            _ => Some(format!(
                "needs Xcode {FIXTURE_XCODE} or later, which reads the fixture's \
                 project.xcproj; this host has {}",
                xcode.as_deref().unwrap_or("no Xcode")
            )),
        }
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
    fn the_subcommands_are_read_from_their_section_only() {
        // Given help text with a subcommands section, and options after it
        let help = "OVERVIEW: x\n\nUSAGE: crampet <subcommand>\n\nSUBCOMMANDS:\n  \
                    init                    Set up.\n  run (default)  Run.\n    \
                    nested  no\n  Upper  no\n\n  see  after a blank line\nOPTIONS:\n  \
                    later  no\n";

        // When / Then only the subcommands section is read
        assert_eq!(subcommands(help), ["init", "run", "see"]);
    }

    #[test]
    fn only_the_fixtures_ios_cases_need_a_mac() {
        // Given a case by name
        let case = |name: &str| Case {
            name: name.to_owned(),
            args: String::new(),
        };
        let needs_a_mac = !cfg!(target_os = "macos");

        // When / Then only the fixtures' iOS cases need a Mac
        assert_eq!(
            case("run-unknown-env").host_dependency().is_some(),
            needs_a_mac
        );
        assert_eq!(
            case("run-unknown-flow").host_dependency().is_some(),
            needs_a_mac
        );
        assert_eq!(case("env-list-fixture").host_dependency(), None);
        assert_eq!(case("help").host_dependency(), None);
    }

    #[test]
    fn the_xcode_major_version_is_read_from_xcodebuild() {
        // When / Then an Xcode version's major number is read, or none
        assert_eq!(xcode_major("Xcode 27.2"), Some(27));
        assert_eq!(xcode_major("Xcode 16.4"), Some(16));
        assert_eq!(xcode_major("Xcode 27"), Some(27));
        assert_eq!(xcode_major("xcodebuild: error"), None);
    }

    #[test]
    fn case_lines_are_parsed_with_or_without_args() {
        // Given case lines, with and without args
        let cases = Case::parse_all("help\t--help\nversion\t--version\nbare\n");

        // When / Then each line is parsed into its name and args
        assert_eq!(cases[1].line(), "version\t--version");
        assert_eq!(cases[2].args, "");
    }
}
