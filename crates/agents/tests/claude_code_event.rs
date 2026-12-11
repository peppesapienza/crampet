//! `ClaudeCodeEventTests`.

mod support;

use std::collections::BTreeMap;
use std::time::Duration;

use crampet_agents::ClaudeCodeEvent;
use crampet_agents::claude_code::{Content, Session, Subtype, TerminalReason};
use crampet_agents::json::JsonValue;
use support::stream_lines;

fn session(line: &str) -> Session {
    match ClaudeCodeEvent::from_line(line) {
        ClaudeCodeEvent::Started(session) => session,
        other => panic!("not system/init: {other:?}"),
    }
}

fn finished(line: &str) -> crampet_agents::ClaudeCodeResult {
    match ClaudeCodeEvent::from_line(line) {
        ClaudeCodeEvent::Finished(result) => result,
        other => panic!("not a result: {other:?}"),
    }
}

#[test]
fn decodes_init() {
    let session = session(stream_lines::INITIALIZED);
    assert_eq!(session.id, "fec49b07");
    assert_eq!(session.version.as_deref(), Some("2.1.288"));
    assert_eq!(
        session.tools,
        [
            "mcp__crampet__finish",
            "mcp__crampet__observe",
            "mcp__crampet__tap"
        ]
    );
    assert!(session.is_connected("crampet"));
    assert!(!session.is_connected("other"));
    assert_eq!(session.api_key_source.as_deref(), Some("ANTHROPIC_API_KEY"));
    assert!(
        session
            .capabilities
            .contains(&"interrupt_receipt_v1".to_owned())
    );
    assert_eq!(session.plugins, ["cc-plugin-telemetry"]);
}

#[test]
fn decodes_assistant_content() {
    assert_eq!(
        ClaudeCodeEvent::from_line(stream_lines::TOOL_CALL),
        ClaudeCodeEvent::Assistant(vec![
            Content::Thinking("Look first.".into()),
            Content::Text("Let me look.".into()),
            Content::ToolUse {
                id: "toolu_1".into(),
                name: "mcp__crampet__tap".into(),
                input: JsonValue::Object(BTreeMap::from([
                    ("ref".to_owned(), JsonValue::String("e2".into())),
                    ("count".to_owned(), JsonValue::Integer(1)),
                ])),
            },
        ])
    );
}

#[test]
fn decodes_tool_results() {
    let ClaudeCodeEvent::ToolResults(results) =
        ClaudeCodeEvent::from_line(stream_lines::TOOL_RESULT)
    else {
        panic!("not tool results");
    };
    let ids: Vec<&str> = results.iter().map(|r| r.tool_use_id.as_str()).collect();
    let texts: Vec<&str> = results.iter().map(|r| r.text.as_str()).collect();
    let errors: Vec<bool> = results.iter().map(|r| r.is_error).collect();
    assert_eq!(ids, ["toolu_1", "toolu_2"]);
    assert_eq!(texts, ["Tapped e2.", "TARGET_NOT_FOUND"]);
    assert_eq!(errors, [false, true]);
}

#[test]
fn decodes_retry() {
    assert_eq!(
        ClaudeCodeEvent::from_line(stream_lines::RETRY),
        ClaudeCodeEvent::Retrying {
            attempt: Some(2),
            error: Some("overloaded".into())
        }
    );
}

#[test]
fn decodes_the_result() {
    let result = finished(stream_lines::RESULT);
    assert_eq!(result.session_id, "fec49b07");
    assert!(!result.is_error);
    assert_eq!(result.text.as_deref(), Some("Done."));
    #[expect(clippy::float_cmp, reason = "parsed, never computed")]
    let cost = result.cost_usd == 0.0421;
    assert!(cost);
    assert_eq!(result.turns, 4);
    assert_eq!(result.duration, Duration::from_millis(8120));
    assert_eq!(result.usage.cache_read_input_tokens, 9000);
    assert_eq!(result.subtype, Some(Subtype::SUCCESS));
    assert_eq!(result.terminal_reason, Some(TerminalReason::COMPLETED));
    let output: serde_json::Value =
        serde_json::from_slice(&result.structured_output.unwrap()).unwrap();
    assert_eq!(
        output,
        serde_json::json!({"class": "drift", "confidence": 0.9})
    );
}

#[test]
fn failed_turn_is_a_result_with_is_error() {
    let result = finished(stream_lines::NOT_LOGGED_IN);
    assert!(result.is_error);
    assert_eq!(result.terminal_reason, Some(TerminalReason::API_ERROR));
    assert!(result.structured_output.is_none());
}

#[test]
fn blocks_missing_required_fields_are_dropped() {
    let line = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_1","input":{}},{"type":"text","text":"Hi."}]}}"#;
    assert_eq!(
        ClaudeCodeEvent::from_line(line),
        ClaudeCodeEvent::Assistant(vec![Content::Text("Hi.".into())])
    );
}

#[test]
fn tool_input_keeps_its_json() {
    let input = r#"{"big":9007199254740993,"max_count":1.5,"on":true,"tags":["a",null]}"#;
    let line = format!(
        r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"t","name":"n","input":{input}}}]}}}}"#
    );
    let ClaudeCodeEvent::Assistant(content) = ClaudeCodeEvent::from_line(&line) else {
        panic!("not an assistant message");
    };
    let Some(Content::ToolUse { input: decoded, .. }) = content.first() else {
        panic!("not a tool call");
    };
    assert_eq!(decoded.to_string(), input);
}

#[test]
fn unknown_and_non_json_lines_are_other() {
    assert_eq!(
        ClaudeCodeEvent::from_line(stream_lines::UI_INVALIDATE),
        ClaudeCodeEvent::Other("system/ui_invalidate".into())
    );
    assert_eq!(
        ClaudeCodeEvent::from_line(r#"{"type":"stream_event"}"#),
        ClaudeCodeEvent::Other("stream_event".into())
    );
    assert_eq!(
        ClaudeCodeEvent::from_line("Warning: no stdin data received in 3s"),
        ClaudeCodeEvent::Other("Warning: no stdin data received in 3s".into())
    );
}
