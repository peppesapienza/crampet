//! The help pages and usage errors the baseline holds (`contracts/baseline/cli`), byte for byte, on
//! every OS: what `scripts/parity/compare.sh` checks against the binary, without one.

use std::fs;
use std::path::PathBuf;

use crampet_cli::commands::Command;
use crampet_cli::help::help;
use crampet_cli::parse::{Invocation, parse};
use crampet_cli::spec::VERSION;

fn baseline() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/baseline/cli")
}

/// A case's arguments, exit code, stdout and stderr.
struct Case {
    name: String,
    args: Vec<String>,
    exit: u8,
    stdout: String,
    stderr: String,
}

fn cases() -> Vec<Case> {
    let index = fs::read_to_string(baseline().join("cases.tsv")).unwrap();
    index
        .lines()
        .map(|line| {
            let (name, args) = line.split_once('\t').unwrap();
            let text = fs::read_to_string(baseline().join(format!("cases/{name}.txt"))).unwrap();
            let (head, rest) = text.split_once("--- stdout\n").unwrap();
            let (stdout, stderr) = rest.split_once("--- stderr\n").unwrap();
            let exit = head
                .lines()
                .find_map(|line| line.strip_prefix("exit: "))
                .unwrap()
                .parse()
                .unwrap();
            Case {
                name: name.to_owned(),
                args: args.split_whitespace().map(str::to_owned).collect(),
                exit,
                stdout: stdout.to_owned(),
                stderr: stderr.to_owned(),
            }
        })
        .collect()
}

/// What the command line prints and exits with when parsing decides it: help, the version or a
/// usage error. `None` for one that runs a command.
fn parsed(args: &[String]) -> Option<(u8, String, String)> {
    match parse(args) {
        Ok(Invocation::Help(path)) => Some((0, format!("{}\n", help(&path)), String::new())),
        Ok(Invocation::Version) => Some((0, format!("{VERSION}\n"), String::new())),
        Ok(Invocation::Command(path, parsed)) => match Command::new(&path, &parsed) {
            Ok(_) => None,
            Err(error) => Some((64, String::new(), error.report(&path))),
        },
        Err(refused) => Some((64, String::new(), refused.report())),
    }
}

#[test]
fn help_pages_and_usage_errors_match_the_baseline_byte_for_byte() {
    // Given the baseline's cases that parsing alone decides
    let mut checked = 0;
    for case in cases() {
        // The cases that run a command, which need a project, a store or Xcode, are the
        // harness's.
        if case.args.iter().any(|arg| arg.starts_with('@')) || case.exit == 2 {
            continue;
        }

        // When each command line is parsed
        let Some((exit, stdout, stderr)) = parsed(&case.args) else {
            assert_ne!(
                case.exit, 64,
                "{} parses, but the baseline refuses it",
                case.name
            );
            continue;
        };

        // Then exit code and both streams are the baseline's
        assert_eq!(exit, case.exit, "{}", case.name);
        assert_eq!(stdout, case.stdout, "{}", case.name);
        assert_eq!(stderr, case.stderr, "{}", case.name);
        checked += 1;
    }
    assert_eq!(checked, 56);
}
