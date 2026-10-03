# 0003 — Own Flow IR; Maestro export-only
Status: Accepted · Date: 2026-09-26

## Context
Deterministic tests need a file format. Candidates: Maestro YAML (familiar, portable), agent-device `.ad`, or our own. Healing needs per-step **intent**, stable step ids for patches,
selector fallbacks, lockable assertions and provenance metadata — none of which Maestro YAML or `.ad` carry.

## Decision
Crampet Flow IR (`*.flow.yaml`): Maestro-inspired YAML (same command names where semantics match) extended
with `intent`, `id`, `fallbacks`, per-platform overrides, `locked`, `note`, `meta`. A strict Maestro YAML exporter is
provided, with documented lossy mappings. There is no Maestro import (owner decision Q4).

## Alternatives considered
- **Maestro YAML as canonical**: portability, but no place for intents/ids without breaking compatibility
  (comments are fragile; `label` is overloaded), and we'd inherit semantics we'd have to execute faithfully.
- **agent-device `.ad` as canonical**: line-oriented, no structure for metadata, and tied to a tool we don't use (ADR-0001).
- **Sidecar metadata file next to Maestro YAML**: two files to keep in sync; heals must patch both.

## Consequences
+ The format is designed for healing and review; we own its evolution.
− We maintain a parser/validator/serialiser and exporters. Mitigated by a small, deliberately limited action set.

## Validation
Exporter round-trip test: exported fixture flows run green on the Maestro CLI (M5).
