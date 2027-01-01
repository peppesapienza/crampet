# 06 — Agents

> **Map** (read a section, not the file)
> - §1 roles (synthesis is deterministic first, LLM second) · §2 device tools served by `agent-tools`
> - §3 `ClaudeCodeCli`, MCP transport · §4 models and budgets · §5 context management · §6 evals

All LLM usage lives in `CrampetAgents`. A **role** is made of: a system prompt (a resource file), a tool
allow-list, an input contract, an output contract (JSON Schema), a model and a budget. The engine calls roles;
roles never call each other.

Agents run on **Claude Code in headless mode**, behind the `AgentBackend` protocol
([ADR-0007](adr/0007-claude-code-agent-backend.md)). By default they use the user's own Claude login in `~/.claude`
([ADR-0017](adr/0017-own-claude-login-by-default.md)); agent variables (an API key, Bedrock/Vertex) and then a
Keychain key come first when set (§3, Auth).

## 1. Roles

| Role | Used in | Input | Output | Tools |
|---|---|---|---|---|
| **Planner** | authoring | user intent, project summary, existing flows (id + intent) | step outline (intents), reused flow refs, required vars/secrets, open questions | none, single structured call |
| **Operator** (port `Explorer`) | authoring | approved plan, vars/secret *names*; starts on the right screen because reused flows (e.g. login) already ran deterministically | Trace (+ `finish` summary, proposed assertions) | Crampet device tools |
| **Synthesiser pass** | authoring | deterministic flow draft + trace summary | JSON Patch on the draft: names, intents, assertions, `optional` flags | none, structured call |
| **Triage** (port `Triager`) | heal | flow, failing step and its intent, the error, the failing screen and the step's last green one, as text | `{ class, confidence, rationale }` | none, structured call |
| **Healer** (port `Healer`) | heal | flow, failing step, its error, triage's reason, the next step, **live device session at the failing step** | JSON Patch (+ Trace), or unreachable | Crampet device tools + `propose_patch`, `report_unreachable` |
| **Code surgeon** (phase 2) | code-repair | flow(s), selector-debt report or regression evidence | unified diff + rationale | Claude Code built-in Read/Grep/Glob (read-only), then Edit, **inside a git worktree** of the app repo |

### The Planner
`PlannerAgent` (`crates/agents/src/roles`, #28) implements the `authoring` crate's `Planner` port over an `AgentBackend`: one
structured turn on the role's model with no tools (`--tools ""`, no MCP server), `AgentRole::Planner`'s prompt
(`Prompts/planner.md`) and schema (`Prompts/planner.schema.json`). It runs in one fixed empty directory under the
scratch directory it's given, so Claude Code's transcripts of its calls land in one folder.
- **Input** (`PlannerAgent::prompt`): the intent, the project's flows (`id: name — intent`), the `${vars}` and
  `${secrets}` names its environments declare, and in a revision the previous plan, with its answers, and the person's
  feedback. The person's and the project's text is in tags and the prompt calls it data.
- **Output** is refused with `AGENT_OUTPUT_INVALID` when it's missing, isn't the schema, breaks `Plan`'s invariants,
  or uses a flow, var or secret the request lacks (`Plan::check`, so a value can't pass for a name). Nothing
  retries: the caller decides. In a revision, the questions the person already answered stay in the plan with their
  answers, whether or not the model asks them again.
- **Failures** from the turn: `is_error` is `AGENT_BACKEND_UNAVAILABLE` with Claude Code's message (a bad key);
  `error_max_budget_usd` and `error_max_turns` are `BUDGET_EXCEEDED` (a budget exists only if `maxBudgetUSD` is
  given, D38); cancelling stops the call, even though `ClaudeCodeCli::run` returns the cancelled turn's
  result, which isn't an answer.
- The port returns only the `Plan`; the call's model and spend reach Engine through `PlannerAgent::on_event`, which
  logs them as `agentStarted` and `agentSpent` with the role (the Synthesiser pass's too). No `ToolBudget` counts them
  (D38).

### The Operator
`OperatorAgent` (`crates/agents/src/roles`, #29) implements the `Explorer` port: one `claude` invocation per
turn on the role's model, with `Prompts/operator.md`, no built-in tools and the session's MCP tool endpoint as its only
tools (boundary 8). Engine makes one per authoring session and gives it what only Engine sees, as closures
(`OperatorAgent.Host`): how the turn ended as the tools recorded it, each invocation's spend for the `ToolBudget`, and
every `ClaudeCodeEvent` for the narration and the event log (`system/init` names the resolved model, D12).
- **Input:** the first turn's message holds the approved plan: its steps, the reused flows that already ran, the open
  questions' answers, the plan's `${vars}` with their values, and its secrets by name only, for `fill_secret`
  (boundary 7); each in a tag, as data. A plan variable with no value is refused (`INVALID_ARGS`) before any turn. An
  answer or rejection feedback is a short message in a tag; feedback also says the recording starts over, since the
  Engine has relaunched the app and run the reused flows again.
- **Resuming:** each `.start` begins a new conversation with a fresh id, kept per session once `claude` reports a
  result, so a retried start never collides with one Claude Code saved; `.answer` and `.feedback` `--resume` it, and
  are refused (`INVALID_ARGS`) when there's none.
- **Output** is what the tools recorded (`finish` or `ask_user`), which wins over how the invocation ended: an agent
  that finished and then hit a cap still finished. A turn that ends with neither comes back as `.asked` with the
  agent's last words, so the person decides how it goes on and the conversation can still resume, rather than an
  unfinished recording passing for a finished one.
- **In a session** (`AuthoringPipeline`): one tool session per authoring session, opened once the reused flows ran,
  with the session's `TraceRecorder`, the project's `dangerousLabels` and a `ToolBudget` of `agents.operator.budget`;
  Claude Code's own caps are set 20% (dollars) and 10 turns past it, so the agent can still call `finish`. Every
  `claude` invocation is a new MCP client, so the tool server starts a fresh MCP server on the same endpoint at each
  `initialize`. A turn that asks after the budget is spent fails the session `BUDGET_EXCEEDED`.
- **Failures** are the Planner's (`BUDGET_EXCEEDED`, `AGENT_BACKEND_UNAVAILABLE`, `CancellationError`), plus
  `AGENT_BACKEND_UNAVAILABLE` when `system/init` says Crampet's server didn't connect. Spend is reported first, for
  failed and cancelled invocations too. Claude Code's caps are the session's: each invocation gets what's left, and a
  turn is refused with `BUDGET_EXCEEDED` once one is spent.

### The Synthesiser pass
`SynthesisReviewerAgent` (`crates/agents/src/roles`, #30) implements the `SynthesisReviewer` port the same way:
one toolless structured turn on `AgentRole::Synthesizer` (`Prompts/synthesizer.md`, `Prompts/synthesizer.schema.json`),
in a fixed `synthesizer` directory under the scratch directory. Its failures are the Planner's.
- **Input** (`SynthesisReviewerAgent::prompt`): the draft's canonical YAML, the approved plan's steps and the Operator's last
  `finish` summary with its proposed checks in words, each in a tag, as data. A closing tag inside the data is broken
  up, for every role, since screen text reaches the summary.
- **Output** is `{ operations: [...] }`, a `FlowPatch`, which the port returns as a `ReviewPatch`: the patch checked
  against the draft in code, whatever the prompt said (boundary 6). A review may reword the flow's name and intent and
  any step's intent, add a note where there's none (the draft's notes are the Synthesizer's warnings and stay), flag an
  action `optional`, promote or drop one of an action's own fallbacks (it can't see the screen, so never a new
  selector), remove an unlocked tap, typing, scroll or keyboard hide to prune a detour the Operator took (a reused
  flow, a launch, an alert's answer and a wait stay: they shape what the next steps meet), and add assertion steps with
  new ids. No action before a check that passes when something is gone (`assertNotVisible`, a `waitFor` absent) may
  be removed or made optional, since the check would then pass because the action didn't run. It may not reorder or add actions, change
  what one does (its text, scrolling, what it waits for, timeout), change an assertion's check, selector or timeout,
  touch a `locked` step, or lock one. A patch that breaks any rule is
  refused whole with `AGENT_OUTPUT_INVALID` naming the step, as is one that doesn't apply; nothing is stripped or
  retried. An empty patch is a draft that reads well.
- Not checked in code: that the flow still reaches its end without a pruned step. Verification runs the reviewed flow
  `defaults.verificationRuns` times.
- **In a session**, a pass that fails leaves the deterministic draft, with a `log` warning: the draft is a flow
  already.

### Synthesis is deterministic first, LLM second
1. Code in the Authoring context (`Synthesizer`) writes the draft without a model
   ([03 Authoring](03-domain-model.md#authoring) has the rules):
   - One step per traced action, grouped under the `stepBoundary` intents; refused actions leave none.
   - Selectors from each `ElementFingerprint` by the ranking ladder, each checked unique on the screen it was picked
     from: `id` → role+label → the same scoped by an ancestor → position (`index`) → point (`tapOn` only, flagged).
   - Implicit waits (D14): a `waitFor` only where no action on the element follows, a `timeoutMs` where the trace
     waited long; typed secrets become `${secrets.X}`, a variable's value `${vars.X}`.
   - `finish`'s and `mark_step`'s proposed assertions (D68) become the assertion steps: a step's where it happened,
     `finish`'s at the end. A plan step left with neither a step nor a check is reported at review.
2. The **Synthesiser pass** then polishes names and intents, proposes final assertions, and flags likely-optional
   steps. Its output is a patch on the draft, so every LLM change is reviewable.

<!-- docs/decisions links to the anchor this heading had before the crate was renamed -->
<a id="2-device-tools-served-by-agenttools"></a>

### Triage
`TriagerAgent` (`crates/agents/src/roles`, #47) implements the `healing` crate's `Triager` port the same way: one
toolless structured turn on `AgentRole::Triage` (`prompts/triager.md`, `prompts/triager.schema.json`), in a fixed
`triage` directory. Its failures are the Planner's.
- **Input** (`TriagerAgent::prompt`): the flow that owns the failing step, that step, the error, the failing screen and
  the last green one, each in a tag, as data, then whether the step is an assertion or locked. The screens are agent
  views with what's off screen, so a control pushed below the fold doesn't look removed; a missing one is said in
  words. Never a screenshot: a picture can't be redacted (boundary 7, ADR-0021). Engine redacts the request.
- **Output** is a `Triage`; anything else is `AGENT_OUTPUT_INVALID`. The prompt leans to `regression` and low
  confidence, since a repair that hides a bug is worse than none.

### The Healer
`HealerAgent` (`crates/agents/src/roles`, #48) implements the `healing` crate's `Healer` port with `prompts/healer.md`,
one `claude` invocation per turn and the session's heal tools (§2) as its only tools. It shares the Operator's
conversation, caps and spend (`roles/conversation.rs`): `Start` begins a conversation and `Retry` resumes it, and the
caps are the heal session's across them. Engine gives it what only Engine sees (`HealerHost`): the outcome the tools
recorded, mapped to a `HealOutcome`, each invocation's spend and every event.
- **Input** (`HealerAgent::prompt`): the flow that owns the failing step, that step, the error, triage's reason, the
  next step and the `${vars}` with their values, each in a tag, as data. Secrets are in the flow by name only.
- **Output** is what the tools recorded, which wins over how the invocation ended. A turn that ends with neither tool
  is `AGENT_OUTPUT_INVALID` (or `BUDGET_EXCEEDED` when a cap stopped it), which the session ends as `needsHuman`. The
  prompt has the agent end that way when the journey needs more than a repair may change, or the budget runs out.

`engine` connects both in a heal session (`heal_pipeline/live.rs`), on `agents.triage.model` and
`agents.healer.model`. The tool session serves the Healer's tools with the project's `dangerousLabels` and the
`agents.healer.budget`, with Claude Code's own caps just past it (D38), and the session's folder keeps the actions as
its `trace.json`.

## 2. Device tools (served by `agent-tools`)

The tool set is closed and implemented over `DeviceSession` by `DeviceTools` (`crates/agent-tools/src/tools/`), whose
tool descriptions and input schemas are the reference for parameters. Planned: `observe`'s `scope`.

**Actions return the screen** (D9): `tap`, `long_press`, `fill`, `hide_keyboard`, `scroll`, `swipe`, `back` and
`handle_alert` wait until the screen settles (it changed and two snapshots agree, or ~3 s pass), then return "The
screen changed:" or "Nothing visible changed." with the new agent view and its refs. So the agent doesn't need an
`observe` after each action. A `scroll` or `swipe` that moves nothing returns after 0.6 s, and `fill` of the text a
field already shows after 0.75 s: the agent can scroll again. For `tap` and `fill`, a layout that only moves isn't a
change ([05 §1.1](device-layer/interfaces.md#11-how-an-action-reaches-an-element), step 5).

| Tool | What it does, what it guarantees |
|---|---|
| `observe` | The agent view of the current screen, with refs `eN` |
| `screenshot` | An image for vision. Used sparingly; `observe` first |
| `tap`, `long_press` | Act on a ref by identity; return the settled screen |
| `fill` | Replaces the field's text (focusing it itself); returns the settled screen |
| `fill_secret` | Like `fill`, with a secret's name: the value is resolved in the tool layer and the model never sees it (below). Listed only when the host gives the tools a `SecretProvider` |
| `scroll` | Brings content in a direction into view (`down` reveals what's below), through the middle of the largest scroll view or of a ref. "Nothing visible changed" means the content ended |
| `swipe` | The same gesture in the finger's direction (`left` over a row reveals its actions, `down` dismisses a sheet), through the middle of a ref or of the screen: never of a scroll view, which would scroll |
| `back` | Taps the navigation bar's back button (the element the normaliser tags `goesBack`; iOS: identifier `BackButton`); an error when the screen has none, as iOS has no hardware back |
| `hide_keyboard` | Returns the settled screen |
| `handle_alert` | Accepts, dismisses or taps a labelled button of a system prompt or an app's alert, waiting ~3 s for one |
| `wait_for` | Waits for exactly one of a text (as shown on screen) or a ref to be visible or gone, up to 30 s; returns the screen and says when it timed out |
| `relaunch` | Quits and starts the app again (reinstalled first to clear its state) and returns its first screen. Listed only when the host gives the tools a relauncher (`LifecycleRelauncher`: reinstall, then launch with the run's arguments) |
| `finish` | A summary and, optionally, proposed assertions (D68): each an intent, a ref on the latest screen and a check (`visible`, or `text` with the exact text). The tool resolves each ref to its element and screen; a ref it can't resolve (stale, or on a system surface) or a `text` check without text is an error result, and nothing is recorded until a `finish` succeeds. **Tells the agent to end its turn**; engine → `AwaitingReview` |
| `mark_step` | Declares the plan step done (drives synthesis and the UI checklist); optional `assertions`, the checks that step made on the current screen, shaped and validated as `finish`'s (a bad one is an error and records nothing). Listed only when the tools record a trace |
| `ask_user` | Records the question and **tells the agent to end its turn**; engine → `NeedsInput`; resumed with the answer |
| `propose_patch` | Healer only: JSON Patch operations and a reason. The host's check (`PatchCheck`, Engine's `HealPatch::new`) runs at once: a refusal is an error result saying why and the turn goes on; a patch it takes **ends the turn** |
| `report_unreachable` | Healer only: what it tried. **Ends the turn** with no repair; recorded in the trace as a note |

`fill_secret` asks the `SecretProvider` the tools were built with and types the value like
`fill`. It only ever says `${secrets.NAME}`: every result of every tool on the session, errors included, is
redacted of the secrets resolved so far (the session's one `SecretScope`), so a field that echoes what was typed shows the placeholder
on later `observe`s too, and a driver error that quotes the text can't leak it. The value is recorded for redaction
before the device is touched, and stays there if the fill then fails: a failed fill may have typed some of it, or
a driver error may quote it, so a short value over-redacting unrelated text is the accepted cost. Whatever else
records a tool session (the trace recorder, below; the authoring event log) must redact through the same scope: the
`DeviceSession` stays inside `DeviceTools`, which hands out its latest screen redacted. An unknown name is a
`SECRET_NOT_FOUND` error result naming it. A `screenshot` is an image and can't be redacted, so it is refused (an
error result naming the secrets and pointing at `observe`) while the screen's element tree shows a resolved secret;
a field the app masks shows bullets and doesn't stop it. The check and the capture are one device turn, so a batched
`fill_secret` can't land between them, and the check's snapshot doesn't move refs. It sees only the tree: text the
app draws without exposing it (a web view, a custom-drawn field) can still show in a picture.

Guards live in the tool layer, not the prompt:
- Refs must name an element of the latest screen. Refs belong to the session: an element keeps its ref while it's
  unmistakably the same (unique identity without an index, within 24 pt of where it was), so batched actions on
  untouched elements work (D10); any other ref is stale and refused.
- Device calls run one at a time, first come first served (D11), so a batch sent concurrently can't interleave.
- System surfaces (SpringBoard alerts) can't be tapped by ref; `handle_alert` handles them. An app's own
  alerts (SwiftUI `.alert`) are in the app's tree, so their buttons have refs like any other element
  ([S1](spikes/01-driver.md#in-app-alerts-2026-10-05)).
- Inputs are schema-validated; what a schema can't say (`wait_for` takes one of `text` and `ref`) is checked in the tool.
- `screenshot` shows the screen as it is, so it is refused while the element tree shows a secret the session typed
  (`observe` redacts it). Prefer `observe`.
- `ask_user` and `finish` end the turn instead of blocking a tool call, which avoids MCP tool timeouts while a human is
  away.
- `tap`, `long_press` and `handle_alert` refuse an element or alert button matching the project's `dangerousLabels`
  with `CONFIRMATION_REQUIRED`, telling the agent to `ask_user` (`DangerousLabels`). A label matches an element's
  label or text, or those of anything inside it (a cell is tapped by its texts), or a button's, whole, ignoring case,
  accents and how spaces are written; `accept` is refused when any of the alert's buttons matches, since the driver
  picks the agreeing one, and `dismiss` never is. The check runs in the device's turn, on the element the action would
  hit, and the refusal quotes the label as `crampet.yaml` writes it, not the app's text. The host's `confirm(label)`
  (on the user's yes) lets one action through; an action that fails (a stale ref, a moved element) keeps it. `crampet device` doesn't apply them: a person types its calls, which is the confirmation; agent sessions
  and `crampet mcp` (#60) do.
- Every screen a tool returns is wrapped in `<untrusted-screen>` … `</untrusted-screen>` lines, inside which the
  view's header says quoted strings are on-screen data. The view escapes newlines in screen text, so the app can't
  close the wrapper early. A refusal that quotes the app (a driver's
  `No element matches label="…"`) escapes what it quotes, so it stays on one line.
- With a `ToolBudget`, every tool but those that end the turn (`endsTurn`) refuses with `BUDGET_EXCEEDED` once a limit is reached
  (§3).

**The trace.** Given a `TraceRecorder` (on the session's `SecretScope`), the tools record the session's
`InteractionTrace` ([03 Device](03-domain-model.md#device-platform-neutral)) in memory; the host persists it and logs
each new entry after every tool call (`crampet device` records none). What's recorded:
- Every call that acts or waits (`observe` and `screenshot` don't), with its element resolved on the screen the call
  started from in the device's turn, so a batched call's screen is the one its ref was resolved on, and how it ended.
- A call that throws is `failed` with its message, its element resolved on the screen before it, so a refusal on an
  element (a dangerous label, `TARGET_NOT_FOUND`) shows in review. A stale ref names no element and leaves no entry,
  nor do invalid arguments or a spent budget: nothing was tried on the device.
- `mark_step`'s boundary, with its resolved assertions when it has any (a trace without the field still reads), `finish` with its resolved assertions (synthesis reads the last), and `ask_user`'s question
  as a note, so the human's reply (which the host records) follows it. A rejected recording's trace is forgotten
  (`TraceRecorder::restart`) and the walk recorded again from a clean launch.
- Every string is redacted through the scope as it's recorded, the screens included (boundary 7).

**A heal session's tools** (`DeviceTools::heal_tools`) are the device tools, `propose_patch` and
`report_unreachable`: no `ask_user`, `finish` or `mark_step`, since nobody answers in a heal, and no `relaunch`, which
would leave the failing step. A `dangerousLabels` refusal is final there: nothing can confirm it.

How a turn ended is the last tool it called that ends one (`finish`, `ask_user`, `propose_patch`,
`report_unreachable`), which the host takes once per turn
(`DeviceTools::take_turn_end`) and maps to the `Explorer` or `Healer` port's outcome: `agents` can't see the tools
(boundary 3). The host starts each turn with `DeviceTools::begin_turn`, which forgets the end and the refused labels an
earlier turn that threw or was cancelled left behind.

## 3. `ClaudeCodeCli`

One child process per agent turn, `claude -p` in stream-json, its arguments built by `Turn`
(`crates/agents/src/claude_code/turn.rs`, verified in [S4](spikes/04-claude-code.md)). What the flags
guarantee:
- `--tools ""`: no built-in tools at all; device roles reach the device only through `--strict-mcp-config` with
  Crampet's MCP server and `--allowedTools "mcp__crampet__*"`, under `--permission-mode dontAsk`.
- `--system-prompt` replaces Claude Code's prompt for every role (S4 finding 12; below).
- The cwd is an empty per-session directory; the environment is an allow-list (below).
- `--bare` only with an API key or a cloud provider: it never reads OAuth, so a
  login turn runs without it, and the user's hooks and CLAUDE.md load too (ADR-0017).
- The prompt comes right after `-p`: `--tools`, `--allowedTools` and `--mcp-config` take several values and would
  swallow a trailing prompt.
- The MCP config (URL + `Authorization: Bearer <token>`) is a 0600 file, so the token isn't on the command line.
- **Environment:** not inherited. `claude` gets `PATH`, `HOME`, `TMPDIR`, user, shell, locale and proxy/CA
  variables, then the agent variables ([ADR-0017](adr/0017-own-claude-login-by-default.md): the login shell's auth
  variables, the ones set in Crampet, the process's), then the credentials, and `CLAUDE_CONFIG_DIR` when one is
  chosen. Only auth variables are taken from the shell and the process (`is_agent_variable`), so a parent
  Claude Code session's `ANTHROPIC_BASE_URL`, tokens and session ids don't leak in; a user sets anything else
  (a gateway's `ANTHROPIC_BASE_URL`) in Crampet by name.
- **`CLAUDE_CONFIG_DIR`** is unset by default: agents run on the user's own `~/.claude` (ADR-0017), its login, and
  its plugins, skills, settings and hooks. A chosen directory (`settings.json` `claudeConfigDirectory`; Crampet
  suggests `~/Library/Application Support/Crampet/claude`; in CI a directory in the workspace) has a login of its
  own and none of that setup: `--bare` alone still loads the user's plugins, skills and agents (only their hooks are
  skipped). Transcripts land at `<config>/projects/<cwd-slug>/<session-id>.jsonl`.
- **Structured roles** (Planner, Triage, Synthesiser pass) add `--json-schema <schema>` and read `structured_output`
  from the `result` line; every turn is stream-json, structured or not. No MCP server.
- **Multi-turn** (user feedback, `ask_user` answers): `--resume <session_id>` with the new message.
- **Streaming:** `ClaudeCodeEvent` decodes each line tolerantly (unknown types and non-JSON lines become `.other`).
  `system/init` provides feature detection (`capabilities`, `claude_code_version`, `mcp_servers`; fail fast if
  `crampet` didn't connect). `assistant`, `stream_event` and `user` messages feed the UI narration. The final `result` provides
  `total_cost_usd`, usage and session id. `system/api_retry` feeds a retry indicator.
- **Cancellation:** cancelling the turn sends SIGINT, which ends the turn cleanly (SIGTERM leaves it
  unfinished); the result Claude Code reports on its way out is kept, so the cost counts. SIGTERM after
  `interrupt_grace_period`.
- **Failures:** a bad or missing key is a normal `result` with `is_error: true` (exit 0); `claude` missing or exiting
  without a result is `AGENT_BACKEND_UNAVAILABLE`.
- **System prompt:** `--system-prompt` replaces Claude Code's default (a coding-assistant prompt, ~6–8k tokens), so
  behaviour depends only on Crampet's prompts and doesn't shift with Claude Code versions. Role prompts are resources in
  `crates/agents/prompts/` (the Operator's is `operator.md`). With real screens the
  prompt is long enough to cache: in S5, Sonnet read almost all of its input from the cache.
- **Budgets:** `ToolBudget` (`agent-tools`) holds the session's `agents.<role>.budget`. Time runs from the tool
  session's start; turns and dollars come from each invocation's result (`num_turns`, `total_cost_usd`), which the
  host adds with `add`, so a resumed conversation counts every invocation's. Once a limit is reached, the MCP tools refuse with `BUDGET_EXCEEDED`, telling the agent to
  call `finish`; planned: the host reads `exceeded` and SIGINTs the turn after a grace period. The CLI's own `--max-turns` and `--max-budget-usd` are a backstop (S4: they stop the loop with
  `error_max_turns` / `error_max_budget_usd`; the dollar cap can overshoot by one API call).
- **Security:** under `--bare` (key and cloud turns) no hooks, CLAUDE.md or keychain reads; a login turn has no
  `--bare`, so they load. A chosen `CLAUDE_CONFIG_DIR` keeps out the user's plugins, skills, agents, settings and
  hooks (with `~/.claude`, the default, they load: ADR-0017); `--strict-mcp-config` keeps out other MCP servers.
  Device roles get no built-in tools (`--tools ""`). Only the Code surgeon runs with cwd in a **git worktree** of the
  user's repo, never their working copy.
- **Auth** (`Authentication` in `claude_code/configuration.rs`, [ADR-0012](adr/0012-claude-login-in-crampets-config-dir.md),
  [ADR-0017](adr/0017-own-claude-login-by-default.md)), in this order:
  1. the agent variables: a cloud provider when `CLAUDE_CODE_USE_BEDROCK` or `…_VERTEX` is on (Bedrock's or Vertex's
     standard variables), else an API key from `ANTHROPIC_API_KEY`;
  2. an API key from the Keychain (saved from the app: `KeychainApiKeyStore`, `dev.crampet.anthropic-api-key`), read
     only when the variables give neither;
  3. the Claude login, the user's own Claude login in the config directory (`~/.claude` unless another is chosen),
     made with Anthropic's `claude auth login`; Claude Code keeps the token in its own Keychain entry and Crampet
     never sees it.

  API-key and cloud turns run under `--bare` and never print their values; `--bare` never reads OAuth, so
  login turns drop it. The agent variables come from the login shell (`LoginShell`: `$SHELL -l -i -c env`
  in a session of its own, so a terminal's zsh doesn't stop itself; once per process, 5 s at most, not on CI), then
  the ones set in Crampet (values in `settings.json`, a secret's in the Keychain under `dev.crampet.agent-variable`),
  then the process, which wins.
  `claude auth status` gives the account's email and plan for display. `Engine` exposes the sign-in, and none of its
  values holds a key, a token or a secret. The `crampet` CLI (`crampet auth`) reads the Keychain through the same
  `Engine`, so macOS asks before it first does (the app made the items).
This sign-in is Claude-specific on purpose (2026-10-23): ADR-0007 has one backend, and `AgentBackend` still speaks
Claude Code's `Turn`, so the Engine API, Settings and `settings.json` name Claude Code. Which agent a role runs on is
already in `crampet.yaml` (`agents.default.agent`, a role's `agent:`; only `claude` today). A second backend
(Codex, say) brings its own login, config directory and key, and the names are generalised then, with an ADR.
`doctor` sends one real, minimal request with the sign-in ([08 §4](08-interfaces.md#4-cli-crampet)), and says what
to do when it fails: sign in again, or check the key. Crampet never offers its own Claude sign-in or stores Claude
tokens.
- **Transcripts:** the Claude session transcript path is stored in the session artifacts for debugging.

`AgentBackend` (`crates/agents/src/backend.rs`) is the smallest seam the roles need: one turn in, its result
out; `ClaudeCodeCli` implements it and tests replace it. It still speaks Claude Code's `Turn` and result (ADR-0007 has
one backend); it is generalised, with an ADR, with a second backend, together with the sign-in. It keeps the door
open for a `MessagesAPIBackend` (direct HTTP) if the CLI becomes a limitation for latency, caching control
or commercial packaging.

### MCP transport
MCP over HTTP is served **inside** the Crampet process (app or CLI), so tool calls land directly in the engine that
owns the device session, trace and event log, with no extra IPC ([ADR-0011](adr/0011-shared-processes-and-http-modules.md)).
- `rmcp`'s streamable HTTP service handles the protocol, stateless: one JSON response per POST, no SSE stream. It
  is mounted on an axum server bound to loopback only (`crates/agent-tools/src/hosting/server.rs`).
- Each agent session gets its own MCP service, routed by path (`/mcp/<session>`) and guarded by a
  per-session bearer token.

Planned (M13): `crampet mcp` (stdio) runs a standalone engine exposing the same device tools, so any MCP client
(Claude Code interactively, other agents) can drive a simulator through Crampet.

## 4. Models & budgets

Per-role config in `crampet.yaml` (`agents.<role>.agent / model / budget`, roles `planner`, `operator`,
`synthesizer`, `triage`, `healer`, and `agents.default.agent` for the roles that don't say;
[03 `crampet.yaml`](03-domain-model.md#crampetyaml)). `crampet author --model` overrides it for one session
(`AuthoringRequest::models`). Planned: `heal --model`, and prompts and defaults for the roles past `planner`, `operator` and `synthesizer`. Budgets live there only (D38): the
operator's is the authoring session's, the healer's the heal session's; single-call roles have none. Defaults:

| Role | Model | Budget default |
|---|---|---|
| Planner, Synthesiser pass, Triage | `sonnet` | single call |
| Operator | `sonnet` | **80 turns · $5 · 20 min** per authoring session |
| Healer | `sonnet` | **40 turns · $2 · 10 min** per heal session |
| Code surgeon | `sonnet` | TBD in phase 2 |

**Sonnet is the default for every role** (D8, owner decision 2026-10-04). In
[S5](spikes/05-agent-loop.md) it completed the Operator task 5/5 in 10 turns for ~$0.026 and ~24 s. Haiku 4.5 also
passed, but cost more (~$0.038: almost none of its input was cached) and took longer. Opus isn't used by default.
Move a role to Haiku only once the eval suite shows no quality loss.

**Defaults are aliases, not ids** (D12, owner decision 2026-10-05). `--model` takes Claude Code's aliases (`sonnet`,
`haiku`, `opus`) or a full id. Claude Code resolves an alias to the latest model of that family for the account it
runs under (API key, Claude login, Bedrock/Vertex), so a new model needs a Claude Code update, not a Crampet release. Crampet never hard-codes a model id.
- **What ran is recorded.** `system/init` reports the resolved id (with Claude Code 2.1.289, `sonnet` → `claude-sonnet-5-5`, `haiku` → `claude-haiku-4-5-20251001`, `opus` → `claude-opus-5-5`). The
  session's event log keeps that event, so every recording, run and heal names the exact model.
- **Pinning.** A project that wants a fixed model sets a full id in `crampet.yaml`. When the alias moves, the evals
  (§6) are the check: rerun them before trusting a new default.

## 5. Context management
- Claude Code handles compaction. We keep tool results small: `observe` returns a pruned text tree, never raw
  JSON, and screenshots only on demand.
- Reused flows run deterministically before the Operator starts, so no tokens are spent on known ground.

## 6. Evals

The fixture app (`fixtures/sample-ios-app`) with scripted UI variants gives regression evals. Run them before
trusting a new model alias, a prompt change or a role on a cheaper model (§4).
- **Authoring** (built, #36): `scripts/evals.sh` authors the intents of `fixtures/sample-ios-app/evals/authoring.json`
  through the real session, then runs each saved flow once more on its own, and writes a report to compare runs
  (`crates/engine/src/evals.rs` documents its fields; the script, its options).
  - Each intent starts from an empty flow library, so the Planner can't reuse the answer; the scripted reviewer
    approves everything, as a hurried human would.
  - It's an ignored test in `engine`, not a `crampet` command: the CLI's surface is a contract
    (`contracts/baseline/`) and evals are a developer's tool. `CRAMPET_EVALS=1` gates it, not `CRAMPET_E2E`, so
    `scripts/check.sh --e2e` doesn't spend money on it.
  - Turns and cost are every role's, also split by role, in a report with `schemaVersion` 2; one without it counts
    the Operator's only.
  - Not yet: N runs per intent for determinism (#33), the UI variants.
- **Triage:** labelled failures (renamed id, moved button, new modal, real bug, crash, backend down) → accuracy.
- **Healing** ([07-healing](07-healing.md#evals)): drift cases → correct patch? **And real-bug cases → no passing
  patch.** That last metric protects users; run it on every prompt or model change.
