# 0001 — All-Swift core linked in-process by app and CLI
Status: Superseded by [0018](0018-rust-rebuild-with-gpui.md) (2026-12-05) · Date: 2026-09-26

## Context
Crampet needs a native macOS UI, a headless CLI for CI, device automation and LLM agents. An earlier draft proposed
a TypeScript engine sidecar, chosen mainly because agent-device (a Node library) was the device layer and the
Anthropic SDKs are first-class in TS. The owner wants the whole codebase in Swift.

## Decision
- All behaviour lives in the root SwiftPM package, split into modules (bounded contexts per ADR-0010). The SwiftUI app and the `crampet`
  CLI both link it in-process.
- There is no engine process and no app⇄engine wire protocol.
- Device automation uses our own XCUITest driver (ADR-0002). Agents run on the Claude Code CLI (ADR-0007).
- Modules that aren't Apple-specific stay Linux-buildable.
- Child processes (simctl, xcodebuild, the driver; later adb) run through swiftlang's
  [swift-subprocess](https://github.com/swiftlang/swift-subprocess) 1.x, used only by the device adapters behind the
  `ProcessRunning` protocol (2026-10-01; since [ADR-0011](0011-shared-processes-and-http-modules.md) it lives in the shared `Processes` module). It replaced a hand-rolled `Process` wrapper: structured cancellation with a
  SIGTERM → SIGKILL teardown, bounded output capture, and Linux support for the future Android adapter. 1.0 has no
  escaping process handle, so long-running children (the driver) keep `run`'s body open for their lifetime and
  receive signals through a stream.

## Alternatives considered
- **TS engine sidecar + Swift shell** (previous draft): native use of agent-device and the Anthropic TS SDK, but two
  languages, a JSON-RPC protocol with codegen, and Node as a runtime dependency.
- **Electron/Tauri**: one language (TS), worse native UX for a macOS-only tool.
- **Swift app shelling out to `agent-device --json`**: keeps the Node dependency and pays process spawn per action.

## Consequences
+ One language, shared `Codable` types everywhere (including with the on-device driver), no IPC for the app.
+ CI parity by construction: the CLI links the same engine.
− We own device automation (ADR-0002) and parse Claude Code's stream-json ourselves (ADR-0007).
− App stability depends on engine code running in-process; heavy work (driver, claude) is in child processes anyway.

## Validation
M1: CLI runs fixture flows 20/20; the app links the same modules without duplication.
