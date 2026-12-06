//! One line typed at the `crampet device` prompt, and the tool list it shows. The prompt itself
//! needs the agents' device tools (M6); the line's grammar is ported now with its tests.

use serde_json::{Map, Value};

use crampet_primitives::CrampetError;
use crampet_primitives::error::Code;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceInput {
    Empty,
    Quit,
    /// `tools`: every tool and its one-line description.
    Tools,
    /// `help [tool]`.
    Help {
        tool: Option<String>,
    },
    /// `observe`, `tap {"ref":"e3"}`, `scroll direction=down`: a tool and its arguments as a JSON
    /// object (`""` for none).
    Call {
        tool: String,
        arguments: String,
    },
}

impl DeviceInput {
    /// `INVALID_ARGS` for a line that isn't a command.
    pub fn new(line: &str) -> Result<Self, CrampetError> {
        let line = line.trim_matches(|c: char| c == ' ' || c == '\t');
        if line.is_empty() {
            return Ok(DeviceInput::Empty);
        }
        let (word, rest) = match line.find(char::is_whitespace) {
            Some(split) => (&line[..split], line[split..].trim_matches([' ', '\t'])),
            None => (line, ""),
        };
        Ok(match word {
            "quit" | "exit" | "q" => DeviceInput::Quit,
            "tools" => DeviceInput::Tools,
            "help" => DeviceInput::Help {
                tool: (!rest.is_empty()).then(|| rest.to_owned()),
            },
            _ => {
                if !is_tool_name(word) {
                    return Err(CrampetError::new(
                        Code::InvalidArguments,
                        format!("`{word}` isn't a tool name"),
                    )
                    .with_hint("Type `tools` for the list, or `help`"));
                }
                DeviceInput::Call {
                    tool: word.to_owned(),
                    arguments: arguments(rest, word)?,
                }
            }
        })
    }
}

/// A tool name: `snake_case`.
fn is_tool_name(word: &str) -> bool {
    word.chars().next().is_some_and(char::is_alphabetic)
        && word.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// `{"ref":"e3"}` as it is, or `ref=e3 timeout_ms=500` as a JSON object: a value that is a JSON
/// number, boolean or null stays one, anything else is a string.
fn arguments(text: &str, tool: &str) -> Result<String, CrampetError> {
    if text.is_empty() || text.starts_with('{') {
        return Ok(text.to_owned());
    }
    let mut object = Map::new();
    for pair in text.split_whitespace() {
        let Some((name, value)) = pair.split_once('=').filter(|(name, _)| !name.is_empty()) else {
            return Err(CrampetError::new(
                Code::InvalidArguments,
                format!("`{pair}` isn't name=value"),
            )
            .with_hint(format!(
                r#"Write the arguments of `{tool}` as {{"ref":"e3"}} or ref=e3"#
            )));
        };
        object.insert(
            name.to_owned(),
            scalar(value).unwrap_or_else(|| Value::String(value.to_owned())),
        );
    }
    // `Map` keeps its keys sorted, as `.sortedKeys` wrote them.
    Ok(Value::Object(object).to_string())
}

/// The number, boolean or null `text` is as JSON, if it is one.
fn scalar(text: &str) -> Option<Value> {
    if !(text == "true" || text == "false" || text == "null" || text.parse::<f64>().is_ok()) {
        return None;
    }
    serde_json::from_str(text).ok()
}

/// A device tool, as the prompt lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub input_schema: String,
}

/// Each tool and its description's first sentence.
pub fn listing(tools: &[Tool]) -> String {
    let width = tools
        .iter()
        .map(|tool| tool.name.chars().count())
        .max()
        .unwrap_or_default();
    tools
        .iter()
        .map(|tool| {
            let summary = tool.description.split('.').next().unwrap_or_default();
            let summary: Vec<&str> = summary.lines().collect();
            format!("{:<width$}  {}", tool.name, summary.join(" "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A tool's description and argument schema.
pub fn tool_help(tools: &[Tool], name: Option<&str>) -> Result<String, CrampetError> {
    let Some(name) = name else {
        return Ok(
            r#"Type a tool and its arguments: tap {"ref":"e3"} or tap ref=e3. `tools` lists them."#
                .to_owned(),
        );
    };
    let Some(tool) = tools.iter().find(|tool| tool.name == name) else {
        let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
        return Err(CrampetError::new(
            Code::InvalidArguments,
            format!("There is no tool `{name}`"),
        )
        .with_hint(format!("The tools are {}", names.join(", "))));
    };
    Ok(format!("{}\n{}", tool.description, tool.input_schema))
}
