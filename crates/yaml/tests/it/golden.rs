//! The M4 exit check (13 §7, O4): every flow and `crampet.yaml` in the repo reads and is written
//! back byte for byte. The flow and config models aren't ported yet (#275, #276), so this works
//! at the node level: it composes each file and writes the tree back with `Writer`'s layout and
//! spelling, keeping the file's choice of plain or quoted for each scalar and of block or flow
//! for each collection. That checks the reader keeps everything the canonical form needs and
//! that the writer's pieces spell it exactly; which value is quoted is the models' choice, and
//! their own round-trips check it.

use std::fs;
use std::path::{Path, PathBuf};

use crampet_primitives::error::Code;
use crampet_yaml::{Format, Node, NodeKind, ScalarStyle, Tag, Writer};

/// The files the exit check covers, found by walking the repo rather than asking git, so the
/// test runs wherever the sources are (`git ls-files '*.flow.yaml' '*crampet.yaml'`).
fn golden_files() -> Vec<PathBuf> {
    fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                // Build output and dependencies, not the repo's own files.
                let skipped = [".git", ".build", "target", "node_modules", "DerivedData"];
                if !skipped.contains(&name.as_str()) {
                    walk(&path, found);
                }
            } else if name.ends_with(".flow.yaml") || name == "crampet.yaml" {
                found.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    walk(&root, &mut found);
    found.sort();
    found
}

/// The file as committed: a checkout with `core.autocrlf` adds CRs, the canonical form has none.
fn read_lf(path: &Path) -> String {
    let bytes = fs::read(path).unwrap();
    String::from_utf8(bytes).unwrap().replace("\r\n", "\n")
}

fn scalar(node: &Node, in_flow: bool) -> String {
    let NodeKind::Scalar { text, style } = &node.kind else {
        panic!("not a scalar: {node:?}")
    };
    match style {
        ScalarStyle::DoubleQuoted => Writer::quoted(text),
        // Numbers, booleans and null are written as they are; text as plain when it can be.
        ScalarStyle::Plain if node.tag() != Tag::Str => text.clone(),
        ScalarStyle::Plain if in_flow => Writer::flow_plain(text),
        ScalarStyle::Plain => Writer::plain(text),
        other => panic!("the canonical writer never writes a {other:?} scalar: {text:?}"),
    }
}

/// A scalar or a flow collection, on one line.
fn inline(node: &Node, in_flow: bool) -> String {
    match &node.kind {
        NodeKind::Scalar { .. } => scalar(node, in_flow),
        NodeKind::Sequence { items, flow: true } => Writer::list(
            &items
                .iter()
                .map(|item| inline(item, true))
                .collect::<Vec<_>>(),
        ),
        NodeKind::Mapping { pairs, flow: true } if pairs.is_empty() => "{}".to_owned(),
        NodeKind::Mapping { pairs, flow: true } => Writer::map(
            &pairs
                .iter()
                .map(|(k, v)| (scalar(k, true), inline(v, true)))
                .collect::<Vec<_>>(),
        ),
        _ => panic!("a block collection inside a flow one: {node:?}"),
    }
}

fn key(node: &Node) -> String {
    scalar(node, false)
}

fn write_mapping(writer: &mut Writer, pairs: &[(Node, Node)], level: usize) {
    for (k, value) in pairs {
        match &value.kind {
            NodeKind::Mapping { pairs, flow: false } => {
                writer.line(level, &key(k), None);
                write_mapping(writer, pairs, level + 1);
            }
            NodeKind::Sequence { items, flow: false } => {
                writer.line(level, &key(k), None);
                for item in items {
                    let NodeKind::Mapping { pairs, flow: false } = &item.kind else {
                        panic!("a list item that isn't a block mapping: {item:?}")
                    };
                    let ((first_key, first_value), rest) = pairs.split_first().unwrap();
                    writer.item(level + 1, &key(first_key), &inline(first_value, false));
                    write_mapping(writer, rest, level + 2);
                }
            }
            _ => writer.line(level, &key(k), Some(&inline(value, false))),
        }
    }
}

fn rewrite(yaml: &str) -> String {
    let format = Format::new("golden", Code::FlowInvalid, None);
    let root = format.node(yaml, None).unwrap();
    let NodeKind::Mapping { pairs, flow: false } = &root.kind else {
        panic!("the file isn't a block mapping")
    };
    let mut writer = Writer::new();
    write_mapping(&mut writer, pairs, 0);
    writer.text()
}

#[test]
fn every_flow_and_config_in_the_repo_is_written_back_byte_for_byte() {
    // Given the repo's flows and config files, found by walking it
    let files = golden_files();
    let flows = files
        .iter()
        .filter(|f| f.to_string_lossy().ends_with(".flow.yaml"))
        .count();
    // 6 flows and 1 crampet.yaml when this was written; fewer means the walk missed them.
    assert!(flows >= 6 && files.len() > flows, "found {files:?}");

    // When / Then each is written back byte for byte
    for file in &files {
        let yaml = read_lf(file);
        assert_eq!(
            rewrite(&yaml),
            yaml,
            "{} isn't written back as it is",
            file.display()
        );
    }
}
