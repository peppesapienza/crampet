import CrampetDevice
import CrampetPrimitives
import Foundation

// Crash reports: simulator apps run as host processes, so their reports land in the host's
// DiagnosticReports folder, tagged with the simulator they ran on.
extension SimctlLifecycle {
  /// How long after a crash its report may take to appear: 4–6 s measured (spike S2), with room.
  static let crashReportDelay: Duration = .seconds(8)

  public func crashReport(appID: String, on id: DeviceID, since: Date) async throws
    -> CrashReport?
  {
    let clock = ContinuousClock()
    let deadline = clock.now + Self.crashReportDelay
    while true {
      if let report = try await crashReports(appID: appID, on: id, since: since).last {
        return report
      }
      guard clock.now < deadline else { return nil }
      try await Task.sleep(for: .seconds(1))
    }
  }

  public func crashReports(appID: String, on id: DeviceID, since: Date) async throws
    -> [CrashReport]
  {
    let files =
      (try? FileManager.default.contentsOfDirectory(
        at: crashReportsDirectory, includingPropertiesForKeys: [.contentModificationDateKey]))
      ?? []
    return
      files
      .filter { $0.pathExtension == "ips" && ($0.modificationDate ?? .distantPast) >= since }
      .compactMap { file in (try? Data(contentsOf: file)).flatMap { IPSReport($0, file: file) } }
      .filter { $0.device == id && $0.report.appID == appID && $0.report.date >= since }
      .map(\.report)
      .sorted { $0.date < $1.date }
  }
}

/// An `.ips` crash report: a JSON header line, then the JSON body.
struct IPSReport {
  let report: CrashReport
  /// The simulator it ran on; `nil` for a crash outside a simulator.
  let device: DeviceID?

  /// `nil` when it isn't an app crash report (other `.ips` files share the folder).
  init?(_ data: Data, file: URL) {
    guard let newline = data.firstIndex(of: UInt8(ascii: "\n")),
      let header = try? JSONDecoder().decode(Header.self, from: data[..<newline]),
      let body = try? JSONDecoder().decode(Body.self, from: data[data.index(after: newline)...]),
      let date = Date(simctlTimestamp: body.captureTime ?? header.timestamp)
    else { return nil }

    let simulatorPrefix = "com.apple.CoreSimulator.SimDevice."
    device = body.coalitionName.flatMap {
      $0.hasPrefix(simulatorPrefix) ? DeviceID(String($0.dropFirst(simulatorPrefix.count))) : nil
    }
    report = CrashReport(
      file: file, appID: header.bundleID, date: date,
      exception: body.exception.map { exception in
        exception.signal.map { "\(exception.type) (\($0))" } ?? exception.type
      },
      // The runtime's own message (Swift's "Fatal error: …") says more than the signal.
      reason: body.asi?.values.flatMap(\.self).first ?? body.termination?.indicator,
      frames: body.faultingFrames)
  }

  private struct Header: Decodable {
    let bundleID: String
    let timestamp: String
  }

  private struct Body: Decodable {
    struct Exception: Decodable {
      let type: String
      let signal: String?
    }
    struct Termination: Decodable {
      let indicator: String?
    }
    struct Thread: Decodable {
      let frames: [Frame]
    }
    struct Frame: Decodable {
      let symbol: String?
      let imageIndex: Int?
    }
    struct Image: Decodable {
      let name: String?
    }

    let captureTime: String?
    let coalitionName: String?
    let exception: Exception?
    let termination: Termination?
    /// Application-specific information: messages by library, e.g. Swift's fatal error.
    let asi: [String: [String]]?
    let faultingThread: Int?
    let threads: [Thread]?
    let usedImages: [Image]?

    /// The crashed thread's top frames as `symbol (image)`; unsymbolicated ones as `? (image)`.
    var faultingFrames: [String] {
      guard let threads, let index = faultingThread, threads.indices.contains(index) else {
        return []
      }
      return threads[index].frames.prefix(8).map { frame in
        let image = frame.imageIndex.flatMap { usedImages?[safe: $0]?.name } ?? "?"
        return "\(frame.symbol ?? "?") (\(image))"
      }
    }
  }
}

extension Array {
  fileprivate subscript(safe index: Int) -> Element? {
    indices.contains(index) ? self[index] : nil
  }
}

extension URL {
  fileprivate var modificationDate: Date? {
    try? resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
  }
}
