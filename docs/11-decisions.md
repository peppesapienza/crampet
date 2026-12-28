# 11 — Owner decisions & open questions

Decisions the owner made. Don't reopen them without asking. Structural ones are also captured in ADRs.

Read one with `grep -rn '^| D44 ' docs/decisions/`. A new decision goes in the matching group file and in this index.

## Decided (2026-09-26 on)

- [Product and stack](decisions/product-and-stack.md): language, audience, licence, UI backend, module structure, errors, Android seams
- [Agents](decisions/agents.md): LLM access, auth, models, budgets, roles, tool results, refs, the authoring session
- [Flows](decisions/flows.md): the flow format, selectors, waiting, interruptions, versions, loading a project's flows
- [Device](decisions/device.md): element identity, input, the UiDriver port, visibility, fingerprints, shared UI vocabulary
- [Runs and projects](decisions/runs-and-projects.md): test data, secrets, environments, run history, evidence, event logs, project identity, the Engine, builds, where the driver is
- [Mac app](decisions/app.md): window chrome, appearance, typefaces, the UI package, windows, previews, the device mirror and replay, where the design is decided

| # | Question | Group |
|---|---|---|
| D0 | Implementation language | [Product and stack](decisions/product-and-stack.md) |
| Q1 | Audience | [Product and stack](decisions/product-and-stack.md) |
| Q1b | Licence | [Product and stack](decisions/product-and-stack.md) |
| Q2 | First iOS UI backend | [Product and stack](decisions/product-and-stack.md) |
| Q3 | LLM access | [Agents](decisions/agents.md) |
| Q4 | Maestro compatibility | [Flows](decisions/flows.md) |
| Q5 | CI heal mode default | [Runs and projects](decisions/runs-and-projects.md) |
| Q6 | Test data | [Runs and projects](decisions/runs-and-projects.md) |
| Q7 | OTP / 2FA | [Runs and projects](decisions/runs-and-projects.md) |
| Q8 | Run history | [Runs and projects](decisions/runs-and-projects.md) |
| Q9 | Flow files | [Flows](decisions/flows.md) |
| Q10 | Budgets | [Agents](decisions/agents.md) |
| Q11 | Min macOS | [Product and stack](decisions/product-and-stack.md) |
| D1 | Module structure | [Product and stack](decisions/product-and-stack.md) |
| D2 | Element identity across the device layer | [Device](decisions/device.md) |
| D3 | `CrampetError` shape | [Product and stack](decisions/product-and-stack.md) |
| D4 | Faster input | [Device](decisions/device.md) |
| D5 | Where the agent view lives | [Agents](decisions/agents.md) |
| D6 | Role vocabulary | [Agents](decisions/agents.md) |
| D7 | Claude auth without an API key | [Agents](decisions/agents.md) |
| D8 | Default model | [Agents](decisions/agents.md) |
| D9 | What action tools return | [Agents](decisions/agents.md) |
| D10 | Ref stability | [Agents](decisions/agents.md) |
| D11 | Overlapping device calls | [Device](decisions/device.md) |
| D12 | How a role names its model | [Agents](decisions/agents.md) |
| D13 | Flow actions in M1 | [Flows](decisions/flows.md) |
| D14 | Waiting in flows | [Flows](decisions/flows.md) |
| D15 | Interruptions | [Flows](decisions/flows.md) |
| D16 | Selector string matching | [Flows](decisions/flows.md) |
| D17 | Flow parsing & versioning | [Flows](decisions/flows.md) |
| D18 | Where the shared UI vocabulary lives | [Device](decisions/device.md) |
| D19 | The `UiDriver` port | [Device](decisions/device.md) |
| D20 | Simulator for E2E tests | [Product and stack](decisions/product-and-stack.md) |
| D21 | SwiftUI's nested twin buttons | [Device](decisions/device.md) |
| D22 | Flow format details | [Flows](decisions/flows.md) |
| D23 | Flow versions | [Flows](decisions/flows.md) |
| D24 | Relations whose anchor matches several elements | [Flows](decisions/flows.md) |
| D25 | A called flow's preconditions | [Flows](decisions/flows.md) |
| D26 | Run evidence | [Runs and projects](decisions/runs-and-projects.md) |
| D27 | What "visible" means | [Device](decisions/device.md) |
| D28 | The OS's own prompts | [Flows](decisions/flows.md) |
| D29 | Device language | [Device](decisions/device.md) |
| D30 | Evidence file names | [Runs and projects](decisions/runs-and-projects.md) |
| D31 | Where a flow's identity comes from | [Flows](decisions/flows.md) |
| D32 | Loading a project's flows | [Flows](decisions/flows.md) |
| D33 | Element fingerprints | [Device](decisions/device.md) |
| D34 | Where the strict YAML reader lives | [Runs and projects](decisions/runs-and-projects.md) |
| D35 | `crampet.yaml` environments | [Runs and projects](decisions/runs-and-projects.md) |
| D36 | Project identity | [Runs and projects](decisions/runs-and-projects.md) |
| D37 | Run history store | [Runs and projects](decisions/runs-and-projects.md) |
| D38 | Where budgets live | [Agents](decisions/agents.md) |
| D39 | Where secret values come from | [Runs and projects](decisions/runs-and-projects.md) |
| D40 | Where an environment's values come from | [Runs and projects](decisions/runs-and-projects.md) |
| D41 | Selecting an environment and restricting flows | [Runs and projects](decisions/runs-and-projects.md) |
| D42 | Event log lines | [Runs and projects](decisions/runs-and-projects.md) |
| D43 | Who redacts secrets from event logs | [Runs and projects](decisions/runs-and-projects.md) |
| D44 | What builds an `Engine` | [Runs and projects](decisions/runs-and-projects.md) |
| D45 | Opening projects, and how calls name one | [Runs and projects](decisions/runs-and-projects.md) |
| D46 | `SessionEvent` payloads | [Runs and projects](decisions/runs-and-projects.md) |
| D47 | Building the app under test | [Runs and projects](decisions/runs-and-projects.md) |
| D48 | The app a build hands out | [Runs and projects](decisions/runs-and-projects.md) |
| D49 | The device `crampet init` writes | [Runs and projects](decisions/runs-and-projects.md) |
| D50 | The authoring session's state machine | [Agents](decisions/agents.md) |
| D51 | Run sessions | [Runs and projects](decisions/runs-and-projects.md) |
| D52 | How plan edits arrive through `reply` | [Agents](decisions/agents.md) |
| D53 | A software keyboard iOS minimizes after typing | [Device](decisions/device.md) |
| D54 | Running on a simulator other than the pinned one | [Runs and projects](decisions/runs-and-projects.md) |
| D55 | Where an installed `crampet` finds the driver | [Runs and projects](decisions/runs-and-projects.md) |
| D56 | Window chrome | [Mac app](decisions/app.md) |
| D57 | Appearance | [Mac app](decisions/app.md) |
| D58 | Typefaces | [Mac app](decisions/app.md) |
| D59 | Where the app's UI code lives | [Mac app](decisions/app.md) |
| D60 | Windows | [Mac app](decisions/app.md) |
| D61 | What previews and app tests run against | [Mac app](decisions/app.md) |
| D62 | Seeing the device | [Mac app](decisions/app.md) |
| D63 | A target under the screen's bars | [Device](decisions/device.md) |
| D64 | What an element's `label`, `text` and `value` mean | [Device](decisions/device.md) |
| D65 | Evidence snapshot files | [Runs and projects](decisions/runs-and-projects.md) |
| D66 | A pinned model no simulator has | [Runs and projects](decisions/runs-and-projects.md) |
| D67 | Where the app's design is decided | [Mac app](decisions/app.md) |
| D68 | What `finish`'s proposed assertions are | [Agents](decisions/agents.md) |
| D69 | How the trace gives synthesis the screen | [Agents](decisions/agents.md) |
| D70 | What the assertion-coverage lint warns about | [Flows](decisions/flows.md) |
| D71 | The walk's screens while authoring | [Agents](decisions/agents.md) |
| D72 | Implementation language, again (Rust + GPUI) | [Product and stack](decisions/product-and-stack.md) |
| D73 | Host platforms (macOS, Linux, Windows; Android and React Native) | [Product and stack](decisions/product-and-stack.md) |
| D74 | The Swift build during the rebuild: migrate first, new features in Rust | [Product and stack](decisions/product-and-stack.md) |
| D75 | What stopping a child process stops in the Rust build (the whole tree) | [Product and stack](decisions/product-and-stack.md) |
| D76 | Where GPUI comes from, and whose components (its own releases, own design system) | [Product and stack](decisions/product-and-stack.md) |
| D77 | The rebuild's working assumptions R-O2, R-O5–R-O7, R-O9, R-O12 (confirmed) | [Product and stack](decisions/product-and-stack.md) |
| D78 | Where the OSes differ in the Rust build (unsafe, env vars, ACLs, Linux keyring, Windows layout) | [Product and stack](decisions/product-and-stack.md) |
| D79 | Where the Rust port may differ from the Swift baseline | [Product and stack](decisions/product-and-stack.md) |
| D80 | Which icons the Rust app draws (Lucide, every OS) | [Mac app](decisions/app.md) |
| D81 | How the Rust app plays a session's video (a frame track, no decoder) | [Mac app](decisions/app.md) |
| D82 | How the Rust app is packaged on each OS (R-O10) | [Product and stack](decisions/product-and-stack.md) |
| D83 | What the Rust app looks like (amends D56, D58, D77) | [Mac app](decisions/app.md) |
| D84 | Simulators without some of iOS's services | [Runs and projects](decisions/runs-and-projects.md) |
| D85 | Flaky flows | [Runs and projects](decisions/runs-and-projects.md) |
| D86 | A driver that stops during a run | [Runs and projects](decisions/runs-and-projects.md) |
| D87 | Healing's limits | [Runs and projects](decisions/runs-and-projects.md) |
| — | Future Android | [Product and stack](decisions/product-and-stack.md) |

## Still open (working assumption in bold; confirm when reached)

| # | Question | Working assumption | Needed by |
|---|---|---|---|
| O1 | Driver distribution: build on first use vs ship prebuilt `.xctestrun` products | **Closed (2026-10-17, D55; amended 2026-10-19): prebuilt for installs, build from source for development.** Installs ship the built products in one layout, found relative to the executable; a checkout and `CRAMPET_DRIVER_SOURCES` build from sources into a cache keyed by Crampet version and Xcode build. Finding prebuilt products is #138 | M1 |
| O2 | MCP transport: in-process streamable HTTP vs stdio shim over a Unix socket | **Closed (S4, 2026-10-03): in-process HTTP**, the SDK's `StatelessHTTPServerTransport` on `CrampetHTTP` (SwiftNIO); `claude` connects ([ADR-0011](adr/0011-shared-processes-and-http-modules.md)) | M0/S4 |
| O3 | Minimum Claude Code version and feature detection strategy | **Pin a minimum in `doctor`**; feature-detect via `system/init.capabilities` | M2 |
| O4 | YAML comments in flows are not preserved on rewrite; notes go in `note:` | **Accept** (canonical writer) | M1 |
| O5 | Name/convention of the test-bypass launch argument | **`-crampetTestMode`**, documented for app teams | M2 |
| O6 | Should `crampet mcp` (standalone device tools for any agent) ship in v1? | **Yes, if cheap after M2**; it's good for adoption | M13 |
| O7 | Where the commercial boundary sits (hosted runners, shared history, team review) | **Undecided**; keep protocols clean | post-v1 |
| O8 | Telemetry for OSS builds | **None by default**; opt-in only if ever added | M13 |
| O9 | What the assertion-coverage lint warns about | **Closed (2026-11-22, D70)** | M2 |

The Rust rebuild's open question (R-O11; the others became D74, D76, D77, D81 and D82) is in [13-rust-rebuild §10](13-rust-rebuild.md#10-open-questions).
