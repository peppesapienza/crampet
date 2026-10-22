import CrampetDevice
import CrampetEngine
import CrampetExecution
import CrampetPersistence
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetProcesses

/// Run sessions of the fixture's flows from `Engine`, as `crampet run` starts them: the app and the
/// driver built, the simulator booted, every flow run, and the events, results and evidence it
/// leaves; and a cancel that leaves no child process. Here rather than in Engine's tests because
/// it needs the serialized `E2E` suite.
///
///     CRAMPET_E2E=1 swift test --filter EngineRunE2ETests
///     CRAMPET_E2E=1 CRAMPET_E2E_DEVICE_ID=<udid> swift test --filter EngineRunE2ETests
///
/// The engine's store is `.build/e2e`, so builds and the driver share the other suites' caches.
extension E2E {
  @Suite
  struct EngineRunE2ETests {
    static let request = RunRequest(
      environment: "local",
      device: ProcessInfo.processInfo.environment["CRAMPET_E2E_DEVICE_ID"].map { DeviceID($0) })

    static func engine() -> Engine {
      Engine(
        configuration: EngineConfiguration(
          store: E2E.output,
          environment: [
            "TEST_USER_EMAIL": "qa@example.com", "SECRET_TEST_USER_PASSWORD": "e2e-password",
          ]))
    }

    @Test(.timeLimit(.minutes(30)))
    func runsTheFixtureFlows() async throws {
      let engine = Self.engine()
      let project = try await engine.openProject(at: E2E.fixture)

      let handle = try await engine.startRun(project, Self.request)
      var entries: [SessionEntry] = []
      for try await entry in await engine.events(handle.session) {
        print("▸ \(entry.seq) \(entry.event)")
        entries.append(entry)
      }

      #expect(entries.last?.event == .stateChanged(state: .completed, error: nil))
      let finished = entries.compactMap { entry in
        if case .runFlowFinished(let result) = entry.event { result } else { nil }
      }
      #expect(finished.map(\.flowID) == handle.flows)
      #expect(
        finished.allSatisfy { $0.status == .passed }, "\(finished.filter { $0.status != .passed })")

      let runs = SQLiteRunRepository(
        store: try IndexStore(at: E2E.output.appending(path: "crampet.sqlite")))
      #expect(try await runs.run(handle.run)?.status == .completed)
      #expect(try await runs.results(in: handle.run).map(\.flowID) == handle.flows)
      for case .artifactCreated(let path) in entries.map(\.event) {
        #expect(
          FileManager.default.fileExists(
            atPath: handle.folder.artifacts.appending(path: path).path(percentEncoded: false)),
          "\(path) wasn't written")
      }
      #expect(try await Self.childProcesses().isEmpty)
    }

    @Test(.timeLimit(.minutes(30)))
    func cancellingMidStepLeavesNoChildProcess() async throws {
      let engine = Self.engine()
      let project = try await engine.openProject(at: E2E.fixture)

      let handle = try await engine.startRun(project, Self.request)
      var entries: [SessionEntry] = []
      for try await entry in await engine.events(handle.session) {
        entries.append(entry)
        // `cancel` returns once the session has ended; for a later step's event it does nothing.
        if case .runStepStarted = entry.event { await engine.cancel(handle.session) }
      }

      #expect(entries.last?.event == .stateChanged(state: .cancelled, error: nil))
      #expect(try await Self.childProcesses().isEmpty)
    }

    @Test(.timeLimit(.minutes(30)))
    func theDeviceStreamsFramesWhileTheRunRuns() async throws {
      let engine = Self.engine()
      let project = try await engine.openProject(at: E2E.fixture)
      let handle = try await engine.startRun(project, Self.request)

      // Iterating waits for the simulator and the driver, which take a build to come up.
      var frames: [DeviceFrame] = []
      for try await frame in try await engine.screenFrames(of: handle.session, rate: 8) {
        frames.append(frame)
        if frames.count == 10 { break }
      }
      #expect(frames.count == 10)
      #expect(frames.allSatisfy { $0.jpeg.starts(with: [0xFF, 0xD8]) })
      #expect(zip(frames, frames.dropFirst()).allSatisfy { $0.capturedAt < $1.capturedAt })

      // The stream ends, without an error, once the run does.
      let following = Task {
        try await engine.screenFrames(of: handle.session).reduce(0) { n, _ in n + 1 }
      }
      await engine.cancel(handle.session)
      _ = try await following.value
      #expect(try await Self.childProcesses().isEmpty)
    }

    /// This process's descendants other than `ps`, which lists them, as `<pid> <command>`.
    static func childProcesses() async throws -> [String] {
      let output = try await ProcessRunner().run(
        ProcessCommand(URL(filePath: "/bin/ps"), ["-A", "-o", "pid=,ppid=,comm="]))
      let rows = output.stdoutText.split(separator: "\n").compactMap { line in
        let fields = line.split(separator: " ", maxSplits: 2, omittingEmptySubsequences: true)
        return fields.count == 3
          ? (pid: Int32(fields[0]), ppid: Int32(fields[1]), comm: fields[2]) : nil
      }
      var family: Set<Int32> = [getpid()]
      var descendants: [String] = []
      var grew = true
      while grew {
        grew = false
        for row in rows {
          guard let pid = row.pid, let ppid = row.ppid, family.contains(ppid), !family.contains(pid)
          else { continue }
          family.insert(pid)
          grew = true
          if !row.comm.hasSuffix("/ps") && row.comm != "ps" {
            descendants.append("\(pid) \(row.comm)")
          }
        }
      }
      return descendants
    }
  }
}
