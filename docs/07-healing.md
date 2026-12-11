# 07 — Self-healing

> **Status:** the design for M11; not built yet (`Healing` is an empty module). Runs today stop at the divergence.

Self-healing is the product's core promise and its biggest risk: **a test that "heals" a real bug into a pass is
worse than no test.** Every design choice here optimises for heal *precision* over heal *rate*.

Prior art: agent-device shipped automatic selector rewriting on replay (`replay -u`) and later turned it into a no-op,
because silent rewrites rarely helped and risked binding tests to the wrong element. Crampet healing is intent-aware,
agent-driven and verified, and it produces a **proposal**, not a rewrite. See [ADR-0005](adr/0005-healing-produces-proposals.md).

## Pipeline

1. **Divergence.** The runner fails a step and records the step id, the expectation, the error code, a snapshot, a
   screenshot and a crash report if any (`divergence.snapshot.json`, `divergence.png`, `crash.ips`). Planned (M11): the
   device log tail, and the `DeviceSession` and driver **kept alive** at that point (today the run moves on).
2. **Deterministic checks (no LLM)**
   - App not running or a crash report present → `regression`. If the crash is in a known system component → `environment`.
   - Build, install, boot, driver health or backend-hook failures → `environment`.
   - Deterministic rerun of the flow from clean state:
     - passes → `flaky` (recorded; repeated flakiness surfaces in the UI as its own problem);
     - fails at the same step → continue to triage;
     - fails at a different step → mark `flaky` and triage the new failure.
3. **Triage (LLM, structured call).** Compares the failing screen with the last-green evidence of the same step and
   with the step intent. Output: `{class, confidence, rationale}`. Below the confidence threshold → `NeedsHuman`.
4. **Heal (drift only).** The Healer gets the live session positioned at the failing step. If the session was lost, it
   is re-positioned by deterministically replaying the earlier steps. The Healer also gets the **step intent**. It must
   achieve the same intent, leave the app where the *next* step expects it, and return a JSON Patch via `propose_patch`.
5. **Invariant checks on the patch (code, no LLM; `crates/healing/src/heal_patch.rs`)**
   - It must not modify or remove `locked` steps or assertion steps, not even an assertion's selector, so the number
     of assertions can't fall.
   - Allowed changes: selectors and fallbacks, platform overrides, adding `waitFor`, adding an `optional` dismissal
     step, inserting steps that reach the same intent (e.g. a new intermediate screen), and changing scroll direction or count.
   - Everything else is refused: the flow's own fields, and an existing step's intent, action, `optional`,
     `timeoutMs`, `locked` or `note`. So is removing or reordering steps, or inserting a `locked` one (only a person
     locks a step).
   - Size limit (default ≤ 5 ops). Anything larger is escalated to `NeedsHuman` as "journey changed".
6. **Verification.** The patched flow runs N times from clean state (default 3), and all runs must pass.
7. **Proposal.** Patch, YAML diff, before/after screenshots, video, triage rationale and cost.
8. **Application**, governed by policy (below).

If the Healer can't reach the intent (the element is genuinely gone, an error screen is shown, …) the session ends
as `SuspectedRegression`, with the exploration trace as evidence. That makes a useful bug report with no patch.

## Heal policy (`crampet.yaml → healing`)

```yaml
healing:
  mode: propose            # off | propose | auto — default: propose (decision Q5)
  autoApply:               # only consulted when mode: auto
    maxOps: 2
    allowedOps: [selector, fallback, waitFor]
    minConfidence: 0.9
```

- `allowedOps` names the changes of Pipeline step 5: `selector`, `fallback`, `override`, `waitFor`, `optionalStep`,
  `insertSteps`, `scroll`.
- The number of verification runs is `defaults.verificationRuns` (3), shared with authoring. A heal session's budget
  is the healer's, `agents.healer.budget` (40 turns, $2, 10 min; Q10, D38). The whole file:
  [03 `crampet.yaml`](03-domain-model.md#crampetyaml).

- **Locally (app):** proposals appear in the Heal inbox. Accepting one writes the flow file, and the user commits.
- **CI (`crampet run --ci`, default `--heal propose`; `--heal` takes only `off` until M11):**
  - The job **fails** for the original failure. Healing never turns red into green in the same run.
  - Verified proposals are written to the artifacts dir as `.patch` files (YAML diffs) plus `heal-summary.md`.
  - Exit codes: `0` passed, `1` failures (with or without proposals), `2` environment error.
  - `--heal auto` (opt-in): applies allowed proposals to the working tree and exits `3` ("passed after healing,
    changes pending") so a pipeline can open a PR. A PR bot is a later integration.

## Selector drift as an early warning
When a step passes via a fallback selector, the runner emits a `selectorDrift` warning. Crampet offers a zero-LLM
proposal ("promote fallback to primary"), which is the cheapest heal and is caught before anything fails.

## Phase 2 hooks
- `SuspectedRegression` + repo access → the Code surgeon inspects `git log`/`git diff` since the last green build to
  point at likely culprits.
- Repeated drift on grade C/D/F selectors → propose `accessibilityIdentifier`s in source (in a worktree), then a
  follow-up flow patch that uses them.
- Flows blocked by auth walls → propose the `-crampetTestMode` bypass in the app's debug configuration.
