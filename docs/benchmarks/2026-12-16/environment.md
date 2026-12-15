# Environment, 2026-12-16

| What | Version |
|---|---|
| Hardware | Apple M1 Pro, 8 cores, 16 GB |
| macOS | 27.0.1 (26A434) |
| Xcode | Xcode 27.2 Build version 27B52 |
| iOS runtime | iOS 27.2 (27.2 - 24B8117) - com.apple.CoreSimulator.SimRuntime.iOS-27-2 |
| Crampet | d6ff166 (0.0.1, release build) |
| Maestro | 2.13.0 |
| agent-device | 0.22.4 (plugins: @agent-device/maestro@0.22.4 (maestro) @agent-device/replay@0.22.4 (ad)) |
| Java (Maestro's, Homebrew openjdk) | openjdk version "27.0.1.1" 2026-11-17 |
| Node (agent-device's) | v24.9.0 |
| Rust | rustc 1.100.1 (20ddd0171 2026-11-25) |

- **Simulator:** one "iPhone 17" made for the benchmark, used by every tool, one tool at a time.
- **App:** a Debug simulator build of `fixtures/sample-ios-app` at the Crampet commit above. Maestro and agent-device
  ran the same `.app`; Crampet builds its own from the same sources.
- **Load:** the machine was shared, with three other simulators booted. The load average during the main run was 4.6 at
  its lowest, 14 in the middle and 49 at its highest, on 8 cores. `raw-loaded/` is an earlier run (2026-12-13), when it
  was mostly 250 to 750.
- **Settings:** analytics and update notices off; agent-device's runner build folder pinned
  (`AGENT_DEVICE_IOS_RUNNER_DERIVED_PATH`); Maestro on its defaults.
- **LLM:** Claude Code 2.1.346, `sonnet` for every tool (Crampet's default role model).
