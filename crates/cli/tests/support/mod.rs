//! Parsing one command's arguments, as the Swift tests' `Command.parse([...])` did.

use crampet_cli::commands::spec_of;
use crampet_cli::help::UsageError;
use crampet_cli::parse::{Parsed, parse_arguments};
use crampet_cli::spec::Spec;

/// `name`'s spec and `args` matched against it.
pub fn parsed(name: &str, args: &[&str]) -> Result<(&'static Spec, Parsed), UsageError> {
    let spec = spec_of(name);
    let words: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    Ok((spec, parse_arguments(spec, &words)?))
}
