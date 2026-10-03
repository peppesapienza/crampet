// Child processes (module CrampetProcesses), shared infrastructure (docs/adr/0011).
// `ProcessRunner` (swift-subprocess) runs commands to completion, or starts long-running children
// that log to a file (`start`) or stream stdout line by line (`startStreaming`); `ProcessRunning`
// lets tests substitute a fake. The only module that imports Subprocess.
// Used by the adapters: DeviceIOS (simctl, xcodebuild, the driver) and Agents (`claude`).
