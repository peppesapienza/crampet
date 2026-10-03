# 0005 — Healing produces verified proposals, never silent rewrites
Status: Accepted · Date: 2026-09-26

## Context
The value of self-healing is fewer false failures; its danger is masking real regressions. agent-device itself
retired its automatic `replay -u` rewrite because it rarely helped and risked binding tests to the wrong target.

## Decision
- Failures go through deterministic checks → rerun → LLM triage. Only `drift` is healed.
- The healer works from the **step intent** on a live session and outputs a JSON Patch.
- Invariants enforced in code: no changes to `locked` or assertion steps, no reduction of assertions, bounded patch size.
- Every patch must pass N clean verification runs.
- The result is a `HealProposal`. Applying it is a separate action governed by policy (`off | propose | auto` with
  narrow allowed ops). **Default everywhere, including CI, is `propose`** (owner decision Q5). A heal never turns a red
  run green in the same run unless `auto` is explicitly enabled.

## Alternatives considered
- **Silent auto-heal at runtime** (common in commercial "self-healing" tools): best UX, worst trust.
- **Selector-only heuristic healing**: cheap and safe but can't handle new screens/interstitials; kept as the zero-LLM
  "promote fallback" path.

## Consequences
+ Precision-first; evidence for every change; auditable history in flow `meta.provenance`.
− Requires human attention; mitigated by the auto policy for the safest op classes.

## Validation
Eval set with bug variants: zero passing patches on real bugs is a release gate (M4).
