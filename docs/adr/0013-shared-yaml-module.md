# 0013 — A shared `YAML` module for Crampet's YAML files
Status: Accepted · Date: 2026-10-13 · Amended by [ADR-0018](0018-rust-rebuild-with-gpui.md) (2026-12-05): the YAML library

## Context
Crampet's users write two YAML files by hand and review them like code: flow files (`Flows`, [04](../04-flow-format.md))
and `.crampet/crampet.yaml` (`Projects`, [03](../03-domain-model.md#crampetyaml)). Both are read strictly (D17): an
unknown key or a value of the wrong kind is an error with the file, line and column, because Crampet rewrites them
canonically and leniency would drop data. More files follow the same rules later (`hooks/*.yaml`; environments' values became dotenv files instead, D40).

The strict reader was built for flow files and lived in `Flows`: `ReadError` (an error at a coding path, located in
Yams' node tree), the `Decoder` helpers (`strictContainer`, `decodeFlagIfPresent`, `decodeKeyword`) and the canonical
writer's scalar spelling. Its errors were always `FLOW_INVALID`. `Projects` depends only on `Primitives`, and Yams was
allowed in `Flows` only (ADR-0010).

## Decision
Add a module **`YAML` → `CrampetYAML`** (Primitives, Yams) that owns reading and writing Crampet's YAML files:
- `YAMLFormat` names a file kind (`flow`, `crampet.yaml`), the `CrampetError` code its errors carry
  (`FLOW_INVALID`, `CONFIG_INVALID`) and the list whose items errors name (`step s3: …`). `decode(_:from:source:)` composes the file, decodes it and locates
  any error in it; `read(_:from:source:)` also returns the file as a `YAMLDocument`, which locates problems found
  after reading the same way (`FlowLibrary`'s `runFlow` to a missing flow).
- `ReadError`, `AnyKey` and the strict `Decoder`/`KeyedDecodingContainer` helpers, public. Keys the format has but
  this Crampet doesn't read yet are `LaterKeys`, each list with its own hint (M1's flow core, iOS only). Each type still reads its
  own part of a file in its `Decodable` conformance, in its own context.
- `YAMLWriting`: the canonical writers' layout and scalar spelling (`line`, `map`, `list`, `plain`, `quoted`).
- **Who may import it:** the domain contexts whose published language is one of these files, `Flows` and
  `Projects`. It replaces the "Yams in `Flows`" exception: `YAML` is now the only module that imports Yams.
- It's Linux-buildable, like the contexts that use it.

## Alternatives considered
- **`Projects` imports `Flows`** for its helpers: adds a supporting → core edge to the context map for parsing
  plumbing alone, and `Flows`' public API grows with things that aren't about flows.
- **A copy in `Projects`**: two strict readers to keep in step, and Yams in a second context.
- **In `Primitives`**: would give the shared kernel a third-party dependency every module then links.

## Consequences
- `Flows` no longer depends on Yams directly. `Flow(yaml:)` is `FlowFormat.file.decode(…)`; flow errors are unchanged.
- `ProjectConfig(yaml:)` reports `CONFIG_INVALID` errors the same way (`crampet.yaml:9:1: Unknown key …`).
- A new YAML file (env, hooks) gets strict reading by declaring a `YAMLFormat` and `Decodable` conformances.
- A file can also be edited as data: `YAMLFormat.value(of:)` gives its `YAMLValue` tree, and
  `decode(_:from:source:)` reads a tree as strictly as a file, locating errors by JSON Pointer. `Flows` applies
  `FlowPatch`es this way ([04 Versioning & patches](../04-flow-format.md#versioning--patches), 2026-10-17).
- Like `Processes` and `HTTP` ([ADR-0011](0011-shared-processes-and-http-modules.md)), it's named after the
  technology because it's plumbing, not a domain concept.

## Validation
`swift test`: the flow reader's error tests pass unchanged after the move; `crampet.yaml` gets the same located
errors and round-trips through its canonical writer.
