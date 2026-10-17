# Spike S5 — End-to-end agent loop

> **Archive.** M0 spike findings, kept for history and not maintained. What was decided is in the ADRs and
> [11-decisions](../11-decisions.md); for how the code works today read the current docs.

Date: 2026-10-03/04 · Claude Code 2.1.288 · Xcode 27.0 · iPhone 17 simulator, iOS 27.0 · fixture app.
Reproduce with `spikes/05-agent-loop/run.sh [--runs N] [--model M] [--headless] [--user-config]`. Each run reinstalls
the fixture, so it starts signed out on Welcome. A run passes only if the agent called `finish` **and** the app's final
screen shows Settings (`settings.signOut`). The agent's word alone doesn't count. Output: `.build/spike-05/report.md`,
`run-N.events.txt`, `run-N.png`.

Task: *"Sign in with the email qa@example.com and the password hunter2, then open the Settings tab."* (launch
arguments `-crampetTestMode -crampetDisableAnimations`, so no one-time code).

**Outcome: the loop works.** Claude Code drives the real app through Crampet's own device tools, over the in-process
MCP endpoint and CrampetDriver: 15 of 15 runs passed in the final configuration. **Sonnet becomes the default model**:
it was as reliable as Haiku, faster and cheaper. **ADR-0007: go.**

## What was built
Real code in the modules (M1/M2 pieces brought forward):
- **`Device`**:
  - `ElementQuery` (platform-neutral: `nativeType`, `identifier`, `label`, `text`, `index`), `ElementTarget`,
    `ElementAction` and `ActionOutcome`.
  - The **`UIDriver`** port, with `snapshot`, `act` and `hideKeyboard` so far.
  - **`DeviceSession`**:
    - session refs (`SessionRefs`);
    - identity queries from nodes (`Snapshot.query(for:)`);
    - actions by identity, with a settle check afterwards;
    - one call at a time, first come first served.
- **`DeviceIOS`**: **`XCUITestUIDriver`**, the `UIDriver` port over `DriverClient`.
- **`AgentTools`**: **`DeviceTools`**: `observe`, `tap`, `fill`, `hide_keyboard`, `finish`.
- **`Agents`**:
  - `AgentRole.operator`, with its system prompt (`Prompts/operator.md`, sent with `--system-prompt`) and default model.
  - `ClaudeCodeCLI.Configuration.configDirectory` can be `nil`, which runs on the user's own `~/.claude`. That's for
    experiments only.

## Results

| Configuration | Model | Passed | Turns | Tool calls | Tool errors | $ (median) | Wall-clock (median) |
|---|---|---|---|---|---|---|---|
| Refs renumbered per snapshot, Crampet's config dir | Haiku 4.5 | 6/6 | 10–12 | 9–10 | 3 runs × 1 (stale ref) | 0.040 | 27 s |
| Stable refs, user's `~/.claude` | Haiku 4.5 | 5/5 | 11 | 9 | 0 | 0.038 | 30 s |
| Stable refs, user's `~/.claude` | **Sonnet 5.5** | 5/5 | 10 | 9 | 0 | **0.026** | **24 s** |

- **Path, every run:** observe → tap "Sign in" → fill email → fill password → tap "Continue" → observe (while the fake
  1 s sign-in runs) → tap "Not Now" on iOS's "Save Password?" sheet → tap the Settings tab → `finish`. That sheet is in
  the app's own tree, so a plain `tap` dismisses it.
- **Tokens:** Sonnet's input came almost entirely from the prompt cache (18 uncached tokens, ~28k cache reads), and
  it wrote ~650 output tokens against Haiku's ~1,650. Haiku sent ~18k tokens uncached per run, probably because its
  minimum cacheable prompt length is higher (inferred, not checked). On this task the bigger model is the cheaper one.
- **Total spend for S5:** about $0.57 of API-equivalent cost (11 billed Haiku runs, 5 Sonnet), counted against the
  subscription.

## Findings
1. **Agents batch actions.** Haiku often sent both `fill`s in one message, planned on the same screen. With refs
   renumbered on every snapshot, the first fill (which shows the keyboard) made the second ref stale: 3 of 6 runs lost a
   turn. **Fix (owner decision, D10):** an element keeps its ref while its identity is unique without an index and it's
   within 24 pt of where it was. Anything else gets a new, never reused number. Batched actions on untouched elements
   then work (0 errors since), and a batched tap still can't land on another screen's element.
2. **Action tools return the settled screen** (owner decision, D9). `tap`, `fill` and `hide_keyboard` wait until the
   screen changed and two snapshots agree, or 3 s pass. Then they return "changed" or "nothing visible changed" with the
   new agent view. No `observe` is needed after each action; the agent called `observe` only to look again while
   sign-in was loading.
3. **`DeviceSession` was reentrant.** An actor call suspends while it settles. A second call could then number refs
   against the same state, commit out of order and leave `latest` older than the screen returned. Claude Code runs our
   (non-read-only) MCP tool calls one after another, so S5 didn't hit it, but other MCP clients and a UI preview would.
   **Fix (owner decision, D11):** calls queue FIFO inside the actor, and a cancelled waiting call leaves the queue
   without running. `commit` refuses a snapshot older than `latest`, and ref numbers never move backwards. Tests fail,
   not hang, without the queue.
4. **Subscription logins expired unattended.** A day after signing in, both Crampet's config directory and the user's
   `~/.claude` failed with "OAuth session expired and could not be refreshed". Meanwhile `claude auth status` still said
   `loggedIn: true`, because it only reads the stored login. A fresh `claude auth login` fixed it. The cause isn't known
   (ordinary expiry, a later login invalidating an earlier one, or server-side). Consequences:
   - `doctor` and the app must check the login with a real, minimal request, not `auth status`.
   - The backend should map that error to a clear "sign in again" message.
   - The harness stops at the first authentication failure.
5. **The final configuration ran on the user's own `~/.claude`** (`--user-config`), because Crampet's directory was
   signed out at the time. The user's plugins, hooks and CLAUDE.md were therefore active; the per-snapshot runs used
   Crampet's isolated directory. Rerun on Crampet's directory before quoting these numbers as the product's.
6. **No wrong targets, no driver refusals** in any run. Every tool error in S5 was the stale-ref guard doing its job
   (finding 1).

## Decisions
- **ADR-0007: go.** Claude Code headless with Crampet's MCP tools works end to end (S4 plumbing, S5 loop).
- **O2 closed** in S4: MCP over in-process HTTP.
- **D8:** Sonnet (`claude-sonnet-5-5`) is the default model for every role; Haiku is a candidate for cheap roles once
  evals exist; Opus isn't used by default. Since D12 (2026-10-05) the default is the alias `sonnet`, and the harness
  reports the id each run resolved to.
- **D9–D11:** findings 1–3 above.
- **ADR-0002: go** (owner, 2026-10-05), on the S1 findings and these 15/15 runs through the driver.

## Next
- M1 picks up `DeviceSession` and `XCUITestUIDriver` as built here (S0's in-app alert was added on 2026-10-05).
- `doctor`: a real login check (finding 4).
- M2: the rest of the device tools (`scroll`, `handle_alert`, `wait_for`, `ask_user`, `fill_secret`, `screenshot`,
  `mark_step`), `InteractionTrace` recording and budgets in the tool layer.
- Rerun S5 on Crampet's own config directory and on the drift variants (`-crampetVariant`) as the first eval cases.
