# 01 — Vision

## Problem

Mobile e2e tests are expensive to write and expensive to keep green. Tools like Maestro made authoring
cheaper (YAML + Studio), but tests are still written by hand and break on every copy change, layout tweak,
new interstitial or renamed identifier. Teams either stop trusting them or stop maintaining them.

## Product thesis

1. **Authoring by intent.** Describe the journey ("log in, go to the Pay tab, generate a single-use card").
   An agent drives the real app on a simulator and records what it did.
2. **Human-validated, then deterministic.** Once a human approves the recording, Crampet compiles it into a
   plain, reviewable, deterministic flow file. Normal runs involve **no AI**, so they are fast, cheap and reproducible.
3. **Self-recovering.** When a flow fails, an agent works out *why*: drift, a real bug, flakiness or the
   environment. For drift it proposes a *verified* patch to the flow, which a human accepts.
4. **Code-aware (phase 2).** With access to the app's source, the agent proposes app changes that make tests
   robust (accessibility identifiers, test bypasses) and points at the change that caused a regression.

## Distribution model

Open source under **MIT**, with a possible commercial layer later (open-core: e.g. shared run history, team
dashboards, hosted runners). The core must stay useful on its own. Commercial features plug in behind the
existing ports (repositories such as `RunRepository`, `AgentBackend`, `SecretProvider`) and never fork the core.

## Goals (v1)

- Native iOS apps (Xcode project/workspace, SwiftUI or UIKit) on the iOS Simulator, from a macOS host.
- Native Android apps on the emulator, and React Native apps on both platforms, from macOS, Linux or Windows (D73).
- The app and the CLI run on macOS, Linux and Windows (D73, [ADR-0018](adr/0018-rust-rebuild-with-gpui.md)).
- Select a project folder, and Crampet detects its type, schemes and bundle id, then builds and installs it.
- Author a flow from natural language with a live, reviewable trace (screenshots, video, agent narration).
- Synthesise deterministic flows with stable selectors, and prove determinism with N verification runs.
- Run suites locally and headless (`crampet run`) with JUnit output.
- Triage and heal proposals with evidence, reviewed in the app or written as patch files in CI.
- Export flows to Maestro YAML.

## Non-goals (v1)

- Physical devices, web apps. The architecture must not block them: detection recognises them and reports "not
  yet supported", and the device layer is platform-neutral ([05-device-layer](05-device-layer.md)).
- iOS from Linux or Windows: Apple's simulator and XCUITest need macOS.
- Replacing unit/snapshot tests. Crampet is for user-journey coverage.
- Healing that applies itself without review (CI default is `propose`).
- Importing Maestro flows (export only).
- Shared/team run history (local only in v1).

## Personas

- **Mobile engineer**: writes a flow while building a feature and wants it green before merging.
- **QA engineer**: owns the suite, reviews heal proposals, and wants trustworthy signal.
- **CI**: runs flows headless, emits results and proposals, and never blocks on a UI.

## Success metrics

- Time from intent to an approved golden flow (target: under 10 min for a 10-step journey).
- Determinism: approved flows pass ≥ 99% on unchanged builds.
- **Heal precision**: the % of accepted proposals that were real drift rather than masked bugs. This is the metric that matters most.
- Cost per authored flow and per heal (tokens, $, wall-clock).

## Glossary

| Term | Meaning |
|---|---|
| **Flow** | A deterministic, versioned test case (`.crampet/flows/**/*.flow.yaml`): a sequence of steps with intents. |
| **Step intent** | The natural-language purpose of a step ("open the Pay tab"). It survives UI changes and drives healing. |
| **Authoring session** | An agent explores the app from a user intent and produces a Trace. |
| **Trace** | An ordered, append-only record of observations and actions during agent exploration. |
| **Synthesis** | Trace → Flow compilation: selector choice, waits, assertions, dead-end removal. |
| **Golden** | A flow a human approved that has passed N verification runs. |
| **Run** | Deterministic execution of flows against a build on a device. No LLM. |
| **Divergence** | The point where a run's expectation didn't match the screen (step + screen state). |
| **Triage** | Classifying a failure as `drift`, `regression`, `flaky`, `environment` or `unknown`. |
| **Heal proposal** | A patch to a flow plus evidence and verification results, pending acceptance. |
| **Selector debt** | Steps that rely on weak selectors (text, position). Input for phase-2 code suggestions. |
| **CrampetDriver** | Crampet's own XCUITest runner that serves a small HTTP API from inside the simulator. |
