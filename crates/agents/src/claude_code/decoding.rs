//! Decoding of stream-json lines into the public model (`ClaudeCodeEvent+Decoding.swift`). The wire
//! shapes stay private to this file. Each reader is as strict as Swift's `Decodable` with
//! `.convertFromSnakeCase`: a required field missing or an optional one of the wrong type fails
//! its whole shape, `null` reads as absent, and `try?` in Swift is `.ok()` here.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::claude_code::event::{ClaudeCodeEvent, Content, McpServerStatus, Session, ToolResult};
use crate::claude_code::model::ClaudeModel;
use crate::claude_code::result::{ClaudeCodeResult, Subtype, TerminalReason, Usage};
use crate::json::{JsonValue, integer, parse};

/// The shape didn't decode.
struct Mismatch;

type Decoded<T> = Result<T, Mismatch>;

impl ClaudeCodeEvent {
    pub fn from_line(line: &str) -> Self {
        let Ok(Value::Object(object)) = parse(line) else {
            return Self::Other(line.to_owned());
        };
        let Ok(Some(kind)) = string(&object, "type") else {
            return Self::Other(line.to_owned());
        };
        let subtype = string(&object, "subtype").ok().flatten();
        event(&kind, subtype.as_deref(), &object).unwrap_or_else(|| {
            Self::Other(
                [Some(kind.as_str()), subtype.as_deref()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("/"),
            )
        })
    }
}

/// The payload's event, or `None` for a type Crampet doesn't use or a payload that doesn't
/// decode.
fn event(kind: &str, subtype: Option<&str>, line: &Map<String, Value>) -> Option<ClaudeCodeEvent> {
    match (kind, subtype) {
        ("system", Some("init")) => session(line).ok().map(ClaudeCodeEvent::Started),
        ("system", Some("api_retry")) => {
            let retry = retry(line).ok();
            Some(ClaudeCodeEvent::Retrying {
                attempt: retry.as_ref().and_then(|retry| retry.0),
                error: retry.and_then(|retry| retry.1),
            })
        }
        ("assistant", _) => {
            let blocks = message_content(line).ok()?;
            Some(ClaudeCodeEvent::Assistant(
                blocks.into_iter().filter_map(Block::content).collect(),
            ))
        }
        ("user", _) => {
            let results: Vec<ToolResult> = message_content(line)
                .ok()?
                .into_iter()
                .filter_map(Block::tool_result)
                .collect();
            (!results.is_empty()).then_some(ClaudeCodeEvent::ToolResults(results))
        }
        ("result", _) => result(line).ok().map(ClaudeCodeEvent::Finished),
        _ => None,
    }
}

fn session(line: &Map<String, Value>) -> Decoded<Session> {
    let servers = optional(line, "mcp_servers", |value| {
        array(value, |server| {
            let server = object(server)?;
            Ok((
                required_string(server, "name")?,
                required_string(server, "status")?,
            ))
        })
    })?;
    let plugins = optional(line, "plugins", |value| {
        array(value, |plugin| required_string(object(plugin)?, "name"))
    })?;
    Ok(Session {
        id: required_string(line, "session_id")?,
        model: string(line, "model")?.map(ClaudeModel::new),
        version: string(line, "claude_code_version")?,
        tools: strings(line, "tools")?.unwrap_or_default(),
        mcp_servers: servers
            .unwrap_or_default()
            .into_iter()
            .map(|(name, status)| (name, McpServerStatus::new(status)))
            .collect::<BTreeMap<_, _>>(),
        capabilities: strings(line, "capabilities")?.unwrap_or_default(),
        plugins: plugins.unwrap_or_default(),
        api_key_source: string(line, "apiKeySource")?,
    })
}

fn retry(line: &Map<String, Value>) -> Decoded<(Option<i64>, Option<String>)> {
    Ok((int(line, "attempt")?, string(line, "error")?))
}

/// A message line's `content`: the blocks, or none when it isn't a list of objects (a user
/// message's may be a plain string).
fn message_content(line: &Map<String, Value>) -> Decoded<Vec<Block>> {
    let message = object(line.get("message").ok_or(Mismatch)?)?;
    Ok(message
        .get("content")
        .and_then(|content| array(content, |block| object(block).map(Block::new)).ok())
        .unwrap_or_default())
}

/// A content block, or `Other` for a type Crampet doesn't use or one missing a field it needs.
enum Block {
    Text(String),
    Thinking(String),
    ToolUse(String, String, JsonValue),
    ToolResult(ToolResult),
    Other,
}

impl Block {
    fn new(block: &Map<String, Value>) -> Self {
        let value = |key| string(block, key).ok().flatten();
        match value("type").as_deref() {
            Some("text") => value("text").map_or(Self::Other, Self::Text),
            Some("thinking") => value("thinking").map_or(Self::Other, Self::Thinking),
            Some("tool_use") => match (value("id"), value("name")) {
                (Some(id), Some(name)) => {
                    let input = present(block, "input")
                        .map_or_else(|| JsonValue::Object(BTreeMap::new()), JsonValue::from_value);
                    Self::ToolUse(id, name, input)
                }
                _ => Self::Other,
            },
            Some("tool_result") => match value("tool_use_id") {
                Some(tool_use_id) => Self::ToolResult(ToolResult {
                    tool_use_id,
                    is_error: boolean(block, "is_error").ok().flatten().unwrap_or(false),
                    text: present(block, "content").map_or_default(tool_result_text),
                }),
                None => Self::Other,
            },
            _ => Self::Other,
        }
    }

    fn content(self) -> Option<Content> {
        match self {
            Self::Text(text) => Some(Content::Text(text)),
            Self::Thinking(thinking) => Some(Content::Thinking(thinking)),
            Self::ToolUse(id, name, input) => Some(Content::ToolUse { id, name, input }),
            Self::ToolResult(_) | Self::Other => None,
        }
    }

    fn tool_result(self) -> Option<ToolResult> {
        match self {
            Self::ToolResult(result) => Some(result),
            _ => None,
        }
    }
}

/// A tool result's `content`: a string, or its list of blocks' texts joined; "" when it's
/// neither.
fn tool_result_text(content: &Value) -> String {
    if let Value::String(text) = content {
        return text.clone();
    }
    let blocks = array(content, |block| {
        let block = object(block)?;
        Ok((required_string(block, "type")?, string(block, "text")?))
    })
    .unwrap_or_default();
    blocks
        .into_iter()
        .filter_map(|(kind, text)| if kind == "text" { text } else { None })
        .collect::<Vec<_>>()
        .join("\n")
}

fn result(line: &Map<String, Value>) -> Decoded<ClaudeCodeResult> {
    let usage = optional(line, "usage", |usage| {
        let usage = object(usage)?;
        Ok(Usage {
            input_tokens: int(usage, "input_tokens")?.unwrap_or(0),
            output_tokens: int(usage, "output_tokens")?.unwrap_or(0),
            cache_creation_input_tokens: int(usage, "cache_creation_input_tokens")?.unwrap_or(0),
            cache_read_input_tokens: int(usage, "cache_read_input_tokens")?.unwrap_or(0),
        })
    })?;
    // Swift reads each denial as an empty struct, which any JSON value decodes to.
    let denials = optional(line, "permission_denials", |denials| {
        array(denials, |_| Ok(()))
    })?;
    let duration_ms = int(line, "duration_ms")?.unwrap_or(0);
    Ok(ClaudeCodeResult {
        session_id: required_string(line, "session_id")?,
        subtype: string(line, "subtype")?.map(Subtype::new),
        is_error: boolean(line, "is_error")?.unwrap_or(false),
        text: string(line, "result")?,
        structured_output: present(line, "structured_output")
            .map(|output| JsonValue::from_value(output).json_data()),
        cost_usd: number(line, "total_cost_usd")?.unwrap_or(0.0),
        turns: int(line, "num_turns")?.unwrap_or(0),
        duration: Duration::from_millis(u64::try_from(duration_ms).unwrap_or(0)),
        usage: usage.unwrap_or_default(),
        terminal_reason: string(line, "terminal_reason")?.map(TerminalReason::new),
        permission_denials: denials.map_or(0, |denials| denials.len()),
    })
}

// Field readers, as Swift's `decode`/`decodeIfPresent`.

/// The field's value, unless it's missing or `null`.
fn present<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object.get(key).filter(|value| !value.is_null())
}

fn optional<T>(
    object: &Map<String, Value>,
    key: &str,
    read: impl FnOnce(&Value) -> Decoded<T>,
) -> Decoded<Option<T>> {
    present(object, key).map(read).transpose()
}

fn object(value: &Value) -> Decoded<&Map<String, Value>> {
    value.as_object().ok_or(Mismatch)
}

fn array<T>(value: &Value, read: impl Fn(&Value) -> Decoded<T>) -> Decoded<Vec<T>> {
    value.as_array().ok_or(Mismatch)?.iter().map(read).collect()
}

fn string(object: &Map<String, Value>, key: &str) -> Decoded<Option<String>> {
    optional(object, key, |value| {
        value.as_str().map(str::to_owned).ok_or(Mismatch)
    })
}

fn required_string(object: &Map<String, Value>, key: &str) -> Decoded<String> {
    string(object, key)?.ok_or(Mismatch)
}

fn strings(object: &Map<String, Value>, key: &str) -> Decoded<Option<Vec<String>>> {
    optional(object, key, |value| {
        array(value, |item| {
            item.as_str().map(str::to_owned).ok_or(Mismatch)
        })
    })
}

fn boolean(object: &Map<String, Value>, key: &str) -> Decoded<Option<bool>> {
    optional(object, key, |value| value.as_bool().ok_or(Mismatch))
}

fn int(object: &Map<String, Value>, key: &str) -> Decoded<Option<i64>> {
    optional(object, key, |value| {
        value.as_number().and_then(integer).ok_or(Mismatch)
    })
}

fn number(object: &Map<String, Value>, key: &str) -> Decoded<Option<f64>> {
    optional(object, key, |value| value.as_f64().ok_or(Mismatch))
}
