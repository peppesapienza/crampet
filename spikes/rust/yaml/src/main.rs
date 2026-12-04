//! Spike #270: what saphyr-parser and serde-saphyr give the strict reader. Prints findings; the
//! write-up is docs/spikes/07-yaml.md.

use saphyr_parser::{Event, Parser};
use serde::Deserialize;

fn events(label: &str, yaml: &str) {
    println!("--- saphyr-parser events: {label}");
    let chars: Vec<char> = yaml.chars().collect();
    let mut parser = Parser::new_from_str(yaml);
    loop {
        match parser.next_event() {
            None => break,
            Some(Err(error)) => {
                println!("  ERROR {error} (line {}, col {})", error.marker().line(), error.marker().col());
                break;
            }
            Some(Ok((event, span))) => {
                let at = span.start;
                let first = chars.get(at.index()).copied().unwrap_or(' ');
                let shown = match &event {
                    Event::Scalar(value, style, anchor, tag) => {
                        format!("Scalar({value:?}, {style:?}, anchor {anchor}, tag {tag:?})")
                    }
                    other => format!("{other:?}"),
                };
                println!("  {}:{} (char {first:?}) {shown}", at.line(), at.col() + 1);
            }
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[allow(dead_code)]
struct Step {
    id: String,
    intent: String,
    optional: Option<bool>,
    timeout_ms: Option<i64>,
}

fn serde(label: &str, yaml: &str) {
    let result: Result<Vec<Step>, _> = serde_saphyr::from_str(yaml);
    match result {
        Ok(value) => println!("--- serde-saphyr {label}: Ok {value:?}"),
        Err(error) => {
            println!("--- serde-saphyr {label}: Err {error}");
            println!("    location {:?}", error.location());
        }
    }
}

fn main() {
    let flow = include_str!(
        "../../../../fixtures/sample-ios-app/.crampet/flows/auth/sign-in.flow.yaml"
    );
    events("sign-in.flow.yaml (first lines)", &flow.lines().take(12).collect::<Vec<_>>().join("\n"));
    events("duplicate key", "id: a\nname: b\nid: c\n");
    events("anchor, alias, tag", "a: &x 1\nb: *x\nc: !!str 2\nd: !custom 3\n");
    events("styles", "a: plain\nb: \"double\"\nc: 'single'\nd: |\n  literal\ne: >\n  folded\nf: \"\\u00e9 \\t\"\n");
    events("syntax: tab indent", "a:\n\tb: 1\n");
    events("syntax: bad mapping", "a: b: c\n");
    events("syntax: unclosed flow", "a: { b: 1\n");
    events("syntax: unclosed quote", "a: \"open\n");
    events("multi-byte columns", "é: { x: \"ü\", y: 1 }\n");
    events("two documents", "a: 1\n---\nb: 2\n");
    events("empty", "");
    events("CRLF", "a: 1\r\nb: { c: 2 }\r\n");
    serde("unknown key", "- id: s1\n  intent: x\n  timeoutMS: 5\n");
    serde("duplicate key", "- id: s1\n  intent: x\n  id: s2\n");
    serde("yes as bool", "- id: s1\n  intent: x\n  optional: yes\n");
    serde("quoted int", "- id: s1\n  intent: x\n  timeoutMs: \"500\"\n");
    serde("text as int", "- id: s1\n  intent: x\n  timeoutMs: soon\n");
    serde("anchor", "- &a { id: s1, intent: x }\n- *a\n");
}
