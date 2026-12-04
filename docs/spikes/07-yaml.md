# Spike #270 — A YAML library for the strict reader and the canonical writer

Date: 2026-12-05 · Rust 1.100.1 · saphyr-parser 0.4.1, serde-saphyr 3.0.0-rc.2 · macOS, with the crate's tests
also run on Linux (docker `rust:1.100`).
Reproduce with `cargo run` in `spikes/rust/yaml` (it prints each parser's events and errors for the cases below). The
port that follows from it is `crates/yaml` (#274), and its tests are the measurements that matter.

## Question
`serde_yaml` is archived. Which maintained library lets `crampet-yaml` do what `YAML` does on Yams (ADR-0013, D17):
- refuse unknown keys and duplicate keys, with messages located by line and column, at the key or at the value;
- name the step an error is in (`flow:9:5: step s1: …`) and locate a patched value by JSON Pointer;
- write the flow file and `crampet.yaml` byte for byte as the Swift writer does (O4)?

## What the Swift module actually does
Two findings that decide the shape before any library is compared:
- **The canonical writer doesn't use Yams.** `YAMLWriting` appends lines itself (`key: value`, `- key: value`,
  `{ a: b }`, `[a, b]`) and spells scalars with its own `plain`/`quoted` rules. Yams' emitter is never called. So the
  writer is ours in Rust too; no library's emitter has to be bent to match it.
- **The reader is Yams' composer plus `Codable`.** Yams composes a node tree (marks, scalar styles, resolved tags),
  and each type's `init(from:)` reads it through `strictContainer`, `decodeFlagIfPresent` and `decodeKeyword`.
  `ReadError` keeps a coding path, and `YAMLFormat` turns it into a location by walking the tree: the key's mark
  for an unknown key, the value's mark otherwise. What the Rust reader needs from a library is that tree: events
  with positions and scalar styles.

## Candidates

| | saphyr-parser 0.4.1 | serde-saphyr 3.0.0-rc.2 |
|---|---|---|
| Level | events (`Scalar`, `MappingStart`…) with spans | serde `Deserializer` |
| Marks | line from 1, column from 0 in characters: Yams' marks are `col + 1` | `Location { line, column }` on its own errors |
| Scalar style | plain, single, double, literal, folded | hidden behind serde |
| Flow or block collection | not in the event; the span starts at `{` or `[` for flow | hidden |
| Duplicate keys | not checked (a composer's job) | refused by default: `duplicate mapping key: id`, at the second one |
| Unknown keys | n/a | `deny_unknown_fields`: `unknown field \`timeoutMS\`, expected one of …` |
| `optional: yes` | `Scalar("yes", Plain)`; the reader decides | read as `true` |
| `timeoutMs: "500"` | `DoubleQuoted`; the reader decides | `invalid i64` |
| Anchors, aliases, tags | anchor ids, `Alias(id)`, `Tag { handle, suffix }` | resolves aliases |
| Syntax errors | `ScanError { marker, info }`, libyaml's wording (`mapping values are not allowed in this context`) | the same, with a source snippet |
| Release | stable 0.4, maintained with `saphyr` | release candidate of a major version |

**serde-saphyr doesn't fit.** The strict reader's messages are Crampet's own (`Unknown key \`timeoutMS\` in a step`,
hint `Expected \`id\`, …`; `` `buton` isn't a role``; `Expected a whole number, found text \`soon\``), placed at the key or
the value, prefixed with the step's id, or located by JSON Pointer for a patch. Serde's errors carry none of that,
and its location is of the node the deserializer stood on. Getting the Swift wording through serde means custom
`Deserialize` impls that can't see the path or the tree. It also reads `yes` as a bool before Crampet can refuse it,
and it's a release candidate.

**saphyr-parser fits.** A ~150-line composer (`crates/yaml/src/compose.rs`) builds the same tree Yams does: marks,
styles, flow or block, aliases replaced by their anchored node, one document, duplicate keys refused at the first one.
Reading then mirrors `Codable` by hand: `Cursor` (a node and its path) and `Mapping` stand for `Decoder` and the
keyed container, `FromYaml` for `Decodable`, `ReadError` and `Format` keep the Swift logic for locating.

## Results
Measured in `crates/yaml`'s tests, on macOS and Linux:
- **Locations match Swift's.** 13 refusals from `ProjectConfigTests` and 10 from `FlowReadingTests`, read with a
  cut-down model through the same API, give the Swift tests' exact messages, line and column included
  (`crampet.yaml:10:28: Unknown key \`runtime\` in an iOS device`, `flow:9:32: step s1: \`buton\` isn't a role`), and
  the patch errors by pointer (`patched flow at /steps/{id=s1}/timeoutMs: …`).
- **Every flow and `crampet.yaml` in the repo is written back byte for byte** (6 flows, 1 config), at the node level:
  compose, then write the tree with `Writer` keeping each scalar's plain or quoted choice and each collection's
  flow or block form. The test walks the repo and reads bytes with CRLF folded to LF, so it runs the same on
  Windows.
- **Yams' scalar rules are ported, not saphyr's.** saphyr follows YAML 1.2; Yams' default resolver is YAML 1.1 style.
  `crates/yaml/src/scalar.rs` ports Yams' resolver (bools `yes`/`on`, ints `0x1F`, `0o17`, `017`, `1_000`, `1:30`,
  floats `.inf`) and its `Int`/`Double` constructors (plain scalars only, so `"500"` stays text), and `Node::is_key`
  looks keys up by text and resolved tag as `Mapping[string]` does. Merge keys (`<<`) are applied as Yams'
  `flatten` applies them.

## Conclusion
- **The library is `saphyr-parser`** (ADR-0018's table), at the event level, with our own composer. `serde-saphyr`
  isn't used.
- **The canonical writer is our own**, as it already is in Swift: `Writer` is `YAMLWriting` with the same layout and
  spelling.
- **The Swift writer's output is not a function of the node tree.** `FlowWriter` and `ConfigWriter` decide from the
  typed model which values are always quoted (selector strings, typed text, launch arguments, prompt titles),
  which are plain when they can be (names, ids), which defaults are left out, the key order, and spellings such as
  `launchApp: {}`. A node tree from a non-canonical file can't be made canonical without the model. The node-level
  round-trip here proves that the reader keeps everything the canonical form needs and that the writer's pieces spell
  it exactly. For #275 and #276 it means: test the writers on the models (read each golden file, write the model,
  compare bytes; and `Flow(yaml: flow.yaml) == flow`), as the Swift tests do.

## Differences from Swift the port keeps or found
None changes how a repo file reads. Each is listed so the owner can decide whether it needs an issue:
- **Anchors, aliases and tags are accepted, as Yams accepts them.** #270 asked whether to reject them. Rejecting
  would be a behaviour change (a file Swift reads would fail), so the port keeps Yams' behaviour. Rejecting them is
  an owner call; it's one check in the composer.
- **Syntax errors use saphyr's wording and marks**, which reuse libyaml's for the cases tried; no Swift test pins
  more than the `This isn't valid YAML:` prefix.
- **A duplicate key is located at its first occurrence**, as Yams' `Dictionary(grouping:)` keeps the first key; the
  Swift tests check only the message.
- **Letters and digits in `plain`** use Rust's `char::is_alphabetic`/`is_numeric` for Swift's
  `Character.isLetter`/`isNumber`: the same for every script Crampet has met, but not identical for combining marks
  (Swift's `Character` is a grapheme, Rust's `char` a scalar).
- **Hex floats** (`0x1p3`), which Swift's `Double(String)` reads, aren't read by Rust's `f64::from_str`.
