import CrampetDevice
import CrampetPrimitives
import CrampetProcesses
import Foundation

extension SimctlLifecycle {
  /// `simctl io recordVideo` (H.264), returning once simctl reports "Recording started".
  public func startVideo(on id: DeviceID, to file: URL) async throws -> VideoRecording {
    let log = FileManager.default.temporaryDirectory
      .appending(path: "crampet-recordVideo-\(UUID().uuidString).log")
    let process = try await runner.start(
      .xcrun(["simctl", "io", id.rawValue, "recordVideo", "--codec=h264", "--force", file.path]),
      output: log)
    let recording = VideoRecording(file: file, process: process, log: log)
    try await recording.waitUntilStarted(timeout: timeout)
    return recording
  }
}

extension SimctlLifecycle {
  /// A `simctl io recordVideo` child; SIGINT stops it and finalises the file.
  public struct VideoRecording: DeviceRecording {
    public let file: URL
    private let process: any RunningProcess
    /// simctl's output, where it says when recording starts and where it wrote the file.
    private let log: URL

    init(file: URL, process: any RunningProcess, log: URL) {
      self.file = file
      self.process = process
      self.log = log
    }

    public func stop() async throws {
      defer { try? FileManager.default.removeItem(at: log) }
      process.interrupt()
      if await process.waitForExit(timeout: .seconds(30)) == nil {
        process.kill()
        throw CrampetError(
          code: .timeout, message: "simctl didn't finish writing \(file.lastPathComponent) in 30 s")
      }
      let size = (try? FileManager.default.attributesOfItem(atPath: file.path)[.size] as? Int) ?? 0
      guard size > 0 else {
        throw CrampetError(
          code: .processFailed, message: "simctl recordVideo wrote no video: \(output)")
      }
    }

    func waitUntilStarted(timeout: Duration) async throws {
      let deadline = ContinuousClock.now + timeout
      while !output.contains("Recording started") {
        guard process.isRunning else {
          let message = "simctl recordVideo failed: \(output)"
          try? FileManager.default.removeItem(at: log)
          throw CrampetError(code: .processFailed, message: message)
        }
        guard ContinuousClock.now < deadline else {
          process.kill()
          try? FileManager.default.removeItem(at: log)
          throw CrampetError(
            code: .timeout, message: "simctl recordVideo didn't start in \(timeout)")
        }
        try await Task.sleep(for: .milliseconds(50))
      }
    }

    private var output: String {
      (try? String(contentsOf: log, encoding: .utf8))?
        .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    }
  }
}
