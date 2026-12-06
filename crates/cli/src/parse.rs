//! The command line to a command: subcommands are found as swift-argument-parser finds them
//! (a default subcommand, `help <path>`), and clap matches a command's own arguments. Its errors
//! become `UsageError`s, which `help` renders as the Swift build did.

use std::collections::BTreeMap;

use clap::ArgAction;
use clap::error::{ContextKind, ContextValue, ErrorKind};

use crate::help::{CommandPath, UsageError, suggestion};
use crate::spec::{Arg, CRAMPET, Kind, Parsing, Spec};

/// What a command line asks for.
#[derive(Debug)]
pub enum Invocation {
    Help(CommandPath),
    Version,
    /// A command and its arguments, which the command checks and converts.
    Command(CommandPath, Parsed),
}

/// A usage error and the command it's about.
#[derive(Debug)]
pub struct Refused {
    pub path: CommandPath,
    pub error: UsageError,
}

impl Refused {
    pub fn report(&self) -> String {
        self.error.report(&self.path)
    }
}

/// A command's arguments as the command line gave them, before their transforms.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Parsed {
    values: BTreeMap<&'static str, Vec<String>>,
    flags: Vec<&'static str>,
}

/// `args` without the program's name.
pub fn parse(args: &[String]) -> Result<Invocation, Refused> {
    let mut path: CommandPath = vec![&CRAMPET];
    let mut rest = args;
    loop {
        let spec = *path.last().unwrap_or(&&CRAMPET);
        if spec.subcommands.is_empty() {
            break;
        }
        let Some(word) = rest.first() else {
            return Ok(
                match spec
                    .default_subcommand
                    .and_then(|name| spec.subcommand(name))
                {
                    Some(default) => {
                        path.push(default);
                        continue;
                    }
                    // A command that only groups others shows its help.
                    None => Invocation::Help(path),
                },
            );
        };
        if path.len() == 1 && word == "help" {
            return Ok(Invocation::Help(help_path(&rest[1..])));
        }
        if let Some(sub) = spec.subcommand(word) {
            path.push(sub);
            rest = &rest[1..];
            continue;
        }
        if is_help(word) {
            return Ok(Invocation::Help(path));
        }
        if word == "--version" {
            return Ok(Invocation::Version);
        }
        if let Some(default) = spec
            .default_subcommand
            .and_then(|name| spec.subcommand(name))
        {
            path.push(default);
            continue;
        }
        let error = if word.starts_with('-') {
            UsageError::UnknownOption {
                option: option_name(word),
                suggestion: None,
            }
        } else {
            UsageError::Unexpected(word.clone())
        };
        return Err(Refused { path, error });
    }
    if rest.iter().any(|word| is_help(word)) {
        return Ok(Invocation::Help(path));
    }
    if rest.iter().any(|word| word == "--version") {
        return Ok(Invocation::Version);
    }
    let spec = *path.last().unwrap_or(&&CRAMPET);
    match parse_arguments(spec, rest) {
        Ok(parsed) => Ok(Invocation::Command(path, parsed)),
        Err(error) => Err(Refused { path, error }),
    }
}

fn is_help(word: &str) -> bool {
    word == "-h" || word == "--help"
}

/// `--name=value` names `--name`.
fn option_name(word: &str) -> String {
    word.split_once('=')
        .map_or(word, |(name, _)| name)
        .to_owned()
}

/// `help auth env`: as far as the words name commands.
fn help_path(words: &[String]) -> CommandPath {
    let mut path: CommandPath = vec![&CRAMPET];
    for word in words {
        let spec = *path.last().unwrap_or(&&CRAMPET);
        match spec.subcommand(word) {
            Some(sub) => path.push(sub),
            None => break,
        }
    }
    path
}

/// Matches a command's own arguments with clap. Required arguments are checked by the command,
/// in declaration order, as swift-argument-parser does while it decodes.
pub fn parse_arguments(spec: &'static Spec, words: &[String]) -> Result<Parsed, UsageError> {
    let mut command = clap::Command::new(spec.name)
        .no_binary_name(true)
        .disable_help_flag(true)
        .disable_version_flag(true)
        .args_override_self(true);
    let mut index = 0;
    for arg in spec.args {
        let id = clap::Arg::new(arg.name);
        let matched = match arg.kind {
            Kind::Positional => {
                index += 1;
                let id = id.index(index).value_name(arg.name);
                if arg.repeated {
                    id.num_args(1..).action(ArgAction::Append)
                } else {
                    id.action(ArgAction::Set)
                }
            }
            Kind::Option => {
                let id = id.long(arg.name).value_name(arg.value);
                match (arg.parsing, arg.repeated) {
                    (Parsing::UpToNextOption, _) => id.num_args(1..).action(ArgAction::Append),
                    (Parsing::Unconditional, repeated) => id
                        .num_args(1)
                        .allow_hyphen_values(true)
                        .action(if repeated {
                            ArgAction::Append
                        } else {
                            ArgAction::Set
                        }),
                    (Parsing::Single, true) => id.num_args(1).action(ArgAction::Append),
                    (Parsing::Single, false) => id.num_args(1).action(ArgAction::Set),
                }
            }
            Kind::Flag => id.long(arg.name).action(ArgAction::SetTrue),
        };
        command = command.arg(matched);
    }
    let matches = command
        .try_get_matches_from(words)
        .map_err(|error| usage_error(spec, &error))?;
    let mut parsed = Parsed::default();
    for arg in spec.args {
        if arg.kind == Kind::Flag {
            if matches.get_flag(arg.name) {
                parsed.flags.push(arg.name);
            }
        } else if let Some(values) = matches.get_many::<String>(arg.name) {
            parsed.values.insert(arg.name, values.cloned().collect());
        }
    }
    Ok(parsed)
}

fn usage_error(spec: &'static Spec, error: &clap::Error) -> UsageError {
    let invalid = match error.get(ContextKind::InvalidArg) {
        Some(ContextValue::String(word)) => word.clone(),
        _ => String::new(),
    };
    match error.kind() {
        ErrorKind::UnknownArgument if invalid.starts_with('-') => {
            let option = option_name(&invalid);
            UsageError::UnknownOption {
                suggestion: suggestion(spec, &option),
                option,
            }
        }
        ErrorKind::UnknownArgument => UsageError::Unexpected(invalid),
        // `--flow` with nothing after it: clap names it `--flow <id>` (or `--flow <id>...`).
        _ => {
            let name = invalid
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .trim_start_matches('-');
            match spec.arg(name) {
                Some(arg) => UsageError::MissingValue(arg),
                None => UsageError::Validation(error.kind().to_string()),
            }
        }
    }
}

impl Parsed {
    pub fn flag(&self, name: &str) -> bool {
        self.flags.contains(&name)
    }

    /// The last value given: a repeated single-value option keeps the last.
    pub fn one(&self, name: &str) -> Option<&str> {
        self.values
            .get(name)
            .and_then(|values| values.last())
            .map(String::as_str)
    }

    pub fn many(&self, name: &str) -> Vec<String> {
        self.values.get(name).cloned().unwrap_or_default()
    }

    /// A required argument's value, or the error naming it.
    pub fn required(&self, spec: &Spec, name: &str) -> Result<String, UsageError> {
        match self.one(name) {
            Some(value) => Ok(value.to_owned()),
            None => Err(UsageError::Missing(arg(spec, name))),
        }
    }

    /// A required repeated argument's values.
    pub fn required_many(&self, spec: &Spec, name: &str) -> Result<Vec<String>, UsageError> {
        let values = self.many(name);
        if values.is_empty() {
            Err(UsageError::Missing(arg(spec, name)))
        } else {
            Ok(values)
        }
    }

    /// `name`'s value through `transform`, whose error says why it's refused.
    pub fn transformed<T>(
        &self,
        spec: &Spec,
        name: &str,
        transform: impl Fn(&str) -> Result<T, String>,
    ) -> Result<Option<T>, UsageError> {
        self.one(name)
            .map(|value| invalid(spec, name, value, &transform))
            .transpose()
    }

    pub fn transformed_many<T>(
        &self,
        spec: &Spec,
        name: &str,
        transform: impl Fn(&str) -> Result<T, String>,
    ) -> Result<Vec<T>, UsageError> {
        self.values
            .get(name)
            .into_iter()
            .flatten()
            .map(|value| invalid(spec, name, value, &transform))
            .collect()
    }

    /// An enum's value: `parse` takes more words than help offers (`--heal propose`).
    pub fn chosen<T>(
        &self,
        spec: &Spec,
        name: &str,
        parse: impl Fn(&str) -> Option<T>,
    ) -> Result<Option<T>, UsageError> {
        self.one(name)
            .map(|value| {
                parse(value).ok_or_else(|| UsageError::NotOneOf {
                    arg: arg(spec, name),
                    value: value.to_owned(),
                })
            })
            .transpose()
    }
}

fn invalid<T>(
    spec: &Spec,
    name: &str,
    value: &str,
    transform: impl Fn(&str) -> Result<T, String>,
) -> Result<T, UsageError> {
    transform(value).map_err(|reason| UsageError::Invalid {
        arg: arg(spec, name),
        value: value.to_owned(),
        reason,
    })
}

/// An argument `spec` declares: the commands ask only for their own.
fn arg(spec: &Spec, name: &str) -> &'static Arg {
    spec.arg(name)
        .unwrap_or_else(|| panic!("`{}` declares no `{name}`", spec.name))
}
