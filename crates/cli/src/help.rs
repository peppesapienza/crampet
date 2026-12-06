//! Help pages and usage errors as swift-argument-parser renders them (`HelpGenerator`,
//! `ErrorMessageGenerator`): 80 columns, labels in a 26-column gutter. The parity baseline holds
//! them byte for byte.

use std::fmt::Write as _;

use crate::spec::{Arg, Kind, Spec};

const SCREEN_WIDTH: usize = 80;
const LABEL_COLUMN: usize = 26;
const HELP_INDENT: usize = 2;

/// The commands from the root to the one in question: `[crampet, auth, env]`.
pub type CommandPath = Vec<&'static Spec>;

/// `crampet auth env`.
pub fn command_name(path: &[&Spec]) -> String {
    path.iter()
        .map(|spec| spec.name)
        .collect::<Vec<_>>()
        .join(" ")
}

/// `crampet run [--flow <id> ...] …`, or `crampet auth <subcommand>`; never wrapped.
pub fn usage(path: &[&Spec]) -> String {
    let name = command_name(path);
    let Some(spec) = path.last() else {
        return name;
    };
    if !spec.subcommands.is_empty() {
        return format!("{name} <subcommand>");
    }
    let mut usage = name;
    for arg in spec.args {
        usage.push(' ');
        usage.push_str(&arg_usage(arg));
    }
    usage
}

fn arg_usage(arg: &Arg) -> String {
    let mut shown = match arg.kind {
        Kind::Positional => format!("<{}>", arg.name),
        Kind::Option => format!("--{} <{}>", arg.name, arg.value),
        Kind::Flag => format!("--{}", arg.name),
    };
    if arg.repeated {
        shown.push_str(" ...");
    }
    if arg.required {
        shown
    } else {
        format!("[{shown}]")
    }
}

/// The page `--help` prints, without the newline `print` adds.
pub fn help(path: &[&Spec]) -> String {
    let Some(spec) = path.last() else {
        return String::new();
    };
    let mut text = String::new();
    if !spec.abstract_text.is_empty() {
        let mut overview = format!("OVERVIEW: {}", spec.abstract_text);
        if !spec.discussion.is_empty() {
            write!(overview, "\n\n{}", spec.discussion).unwrap_or_default();
        }
        text.push_str(&wrap(&overview, SCREEN_WIDTH, 0));
        text.push_str("\n\n");
    }
    write!(text, "USAGE: {}\n\n", usage(path)).unwrap_or_default();

    let mut sections: Vec<(&str, String)> = Vec::new();
    let positionals: String = spec
        .args
        .iter()
        .filter(|arg| arg.kind == Kind::Positional)
        .map(|arg| element(&arg.label(), &annotated(arg)))
        .collect();
    if !positionals.is_empty() {
        sections.push(("ARGUMENTS", positionals));
    }
    let mut options: String = spec
        .args
        .iter()
        .filter(|arg| arg.kind != Kind::Positional)
        .map(|arg| element(&arg.label(), &annotated(arg)))
        .collect();
    options.push_str(&element("--version", "Show the version."));
    options.push_str(&element("-h, --help", "Show help information."));
    sections.push(("OPTIONS", options));
    if !spec.subcommands.is_empty() {
        let subcommands: String = spec
            .subcommands
            .iter()
            .map(|sub| {
                let label = if spec.default_subcommand == Some(sub.name) {
                    format!("{} (default)", sub.name)
                } else {
                    sub.name.to_owned()
                };
                element(&label, sub.abstract_text)
            })
            .collect();
        sections.push(("SUBCOMMANDS", subcommands));
    }
    let rendered: Vec<String> = sections
        .into_iter()
        .map(|(title, elements)| format!("{title}:\n{elements}"))
        .collect();
    text.push_str(&rendered.join("\n"));
    if !spec.subcommands.is_empty() {
        let root = path.first().map_or("crampet", |root| root.name);
        let below: String = path.iter().skip(1).fold(String::new(), |mut below, spec| {
            below.push_str(spec.name);
            below.push(' ');
            below
        });
        write!(
            text,
            "\n  See '{root} help {below}<subcommand>' for detailed help."
        )
        .unwrap_or_default();
    }
    text
}

/// The abstract with its default and values, as help shows it.
fn annotated(arg: &Arg) -> String {
    let default = arg.default.map(|value| format!("default: {value}"));
    let annotation = if arg.values.is_empty() {
        default.map(|default| format!(" ({default})"))
    } else {
        let values = format!("values: {}", arg.values.join(", "));
        Some(match default {
            Some(default) => format!(" ({values}; {default})"),
            None => format!(" ({values})"),
        })
    };
    format!("{}{}", arg.help, annotation.unwrap_or_default())
}

/// A row of a section: the label in the gutter and the abstract beside it, or below it when the
/// label fills the gutter.
fn element(label: &str, abstract_text: &str) -> String {
    let padded = format!("{}{label}", " ".repeat(HELP_INDENT));
    let wrapped = wrap(abstract_text, SCREEN_WIDTH, LABEL_COLUMN);
    if padded.chars().count() < LABEL_COLUMN {
        let rest: String = wrapped.chars().skip(LABEL_COLUMN).collect();
        format!("{padded:<LABEL_COLUMN$}{rest}\n")
    } else {
        format!("{padded}\n{wrapped}\n")
    }
}

/// swift-argument-parser's `String.wrapped(to:wrappingIndent:)`: lines of at most `width` minus
/// `indent` characters, broken at the chunk's last newline, else its last space, else the next
/// space; every line but an empty one is indented.
pub fn wrap(text: &str, width: usize, indent: usize) -> String {
    let columns = width.saturating_sub(indent);
    let chars: Vec<char> = text.chars().collect();
    if columns == 0 {
        return text.to_owned();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut start = 0;
    loop {
        let end = (start + columns).min(chars.len());
        let chunk = &chars[start..end];
        if let Some(newline) = chunk.iter().rposition(|c| *c == '\n') {
            let before: String = chars[start..start + newline].iter().collect();
            lines.extend(before.split('\n').map(str::to_owned));
            start += newline + 1;
        } else if end == chars.len() {
            lines.push(chars[start..].iter().collect());
            break;
        } else if let Some(space) = chunk.iter().rposition(|c| *c == ' ') {
            lines.push(chars[start..start + space].iter().collect());
            start += space + 1;
        } else if let Some(space) = chars[start..].iter().position(|c| *c == ' ') {
            lines.push(chars[start..start + space].iter().collect());
            start += space + 1;
        } else {
            lines.push(chars[start..].iter().collect());
            break;
        }
    }
    lines
        .into_iter()
        .map(|line| {
            if line.is_empty() {
                line
            } else {
                format!("{}{line}", " ".repeat(indent))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A command line swift-argument-parser would refuse; exits 64.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsageError {
    UnknownOption {
        option: String,
        suggestion: Option<String>,
    },
    Unexpected(String),
    MissingValue(&'static Arg),
    Missing(&'static Arg),
    /// A transform refused the value, saying why.
    Invalid {
        arg: &'static Arg,
        value: String,
        reason: String,
    },
    /// Not one of the values an enum takes.
    NotOneOf {
        arg: &'static Arg,
        value: String,
    },
    /// A command's own check across its arguments (`validate()`).
    Validation(String),
}

impl UsageError {
    pub fn message(&self) -> String {
        match self {
            UsageError::UnknownOption { option, suggestion } => match suggestion {
                Some(suggestion) => {
                    format!("Unknown option '{option}'. Did you mean '{suggestion}'?")
                }
                None => format!("Unknown option '{option}'"),
            },
            UsageError::Unexpected(word) => format!("Unexpected argument '{word}'"),
            UsageError::MissingValue(arg) => format!("Missing value for '{}'", arg.label()),
            UsageError::Missing(arg) => format!("Missing expected argument '{}'", arg.label()),
            UsageError::Invalid { arg, value, reason } => {
                format!(
                    "The value '{value}' is invalid for '{}': {reason}",
                    arg.label()
                )
            }
            UsageError::NotOneOf { arg, value } => {
                let values: Vec<String> = arg.values.iter().map(|v| format!("'{v}'")).collect();
                format!(
                    "The value '{value}' is invalid for '{}'. Please provide one of {}.",
                    arg.label(),
                    values.join(", ")
                )
            }
            UsageError::Validation(message) => message.clone(),
        }
    }

    fn arg(&self) -> Option<&'static Arg> {
        match self {
            UsageError::MissingValue(arg)
            | UsageError::Missing(arg)
            | UsageError::Invalid { arg, .. }
            | UsageError::NotOneOf { arg, .. } => Some(arg),
            UsageError::UnknownOption { .. }
            | UsageError::Unexpected(_)
            | UsageError::Validation(_) => None,
        }
    }

    /// What stderr gets: the error, the argument's help, the usage and where to read more.
    pub fn report(&self, path: &[&Spec]) -> String {
        let mut text = format!("Error: {}\n", self.message());
        if let Some(arg) = self.arg() {
            writeln!(text, "Help:  {}  {}", arg.label(), arg.help).unwrap_or_default();
        }
        writeln!(text, "Usage: {}", usage(path)).unwrap_or_default();
        writeln!(
            text,
            "  See '{} --help' for more information.",
            command_name(path)
        )
        .unwrap_or_default();
        text
    }
}

/// The option of `spec` nearest `option` (`--flwo` → `--flow`), within an edit distance of 3.
pub fn suggestion(spec: &Spec, option: &str) -> Option<String> {
    if !option.starts_with("--") {
        return None;
    }
    spec.args
        .iter()
        .filter(|arg| arg.kind != Kind::Positional)
        .map(|arg| {
            let name = format!("--{}", arg.name);
            let distance = edit_distance(&name, option);
            (name, distance)
        })
        .filter(|(_, distance)| *distance < 4)
        .min_by_key(|(_, distance)| *distance)
        .map(|(name, _)| name)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let substitution = previous[j] + usize::from(ca != cb);
            current.push(substitution.min(previous[j + 1] + 1).min(current[j] + 1));
        }
        previous = current;
    }
    previous[b.len()]
}
