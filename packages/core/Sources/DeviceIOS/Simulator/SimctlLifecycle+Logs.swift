import CrampetDevice
import CrampetPrimitives
import Foundation

// App logs: the unified log inside the simulator, through `simctl spawn … log show`.
extension SimctlLifecycle {
  /// Lines at info level and above (debug isn't persisted unless the app enables it).
  public func appLogs(appID: String, on id: DeviceID, since: Date) async throws -> [LogLine] {
    let executable = try await executable(of: appID, on: id)
    let output = try await simctl([
      "spawn", id.rawValue, "log", "show", "--style", "ndjson", "--info",
      // `@<epoch>` sidesteps time zones; log show rejects ISO 8601 dates.
      "--start", "@\(Int(since.timeIntervalSince1970.rounded(.down)))",
      "--predicate", "process == \"\(executable)\"",
    ])
    return try [LogLine](simctlLogShow: output.stdout).filter { $0.date >= since }
  }

  /// The app's executable name (`CFBundleExecutable`), which is what the log knows it by.
  func executable(of appID: String, on id: DeviceID) async throws -> String {
    let output = try await simctl(["appinfo", id.rawValue, appID])
    // simctl prints an old-style (OpenStep) property list.
    guard let info = try? PropertyListDecoder().decode(AppInfo.self, from: output.stdout) else {
      throw CrampetError(
        code: .processFailed, message: "\(appID) isn't installed on \(id)",
        hint: "Install the app before reading its logs")
    }
    return info.executable
  }

  /// What `simctl appinfo` prints about an installed app, of which we read the executable.
  private struct AppInfo: Decodable {
    let executable: String

    enum CodingKeys: String, CodingKey {
      case executable = "CFBundleExecutable"
    }
  }
}

extension [LogLine] {
  /// Decodes `log show --style ndjson`: one JSON event per line, ending with a summary line.
  init(simctlLogShow ndjson: Data) throws {
    let decoder = JSONDecoder()
    self = try ndjson.split(separator: UInt8(ascii: "\n")).compactMap { line in
      guard let event = try? decoder.decode(SimLogEvent.self, from: Data(line)),
        event.eventType == "logEvent"
      else { return nil }
      guard let date = Date(simctlTimestamp: event.timestamp) else {
        throw CrampetError(
          code: .internal, message: "Unreadable log timestamp '\(event.timestamp)'")
      }
      let subsystem = event.subsystem.flatMap { $0.isEmpty ? nil : $0 }
      return LogLine(
        date: date, level: LogLine.Level(simctl: event.messageType), subsystem: subsystem,
        category: event.category.flatMap { $0.isEmpty ? nil : $0 }, message: event.eventMessage,
        isSystem: subsystem?.hasPrefix("com.apple.") ?? false)
    }
  }
}

/// The fields of a `log show --style ndjson` event that a `LogLine` needs.
private struct SimLogEvent: Decodable {
  let eventType: String?
  let timestamp: String
  let messageType: String
  let subsystem: String?
  let category: String?
  let eventMessage: String
}

extension LogLine.Level {
  /// From the log's `messageType`: `Debug`, `Info`, `Default`, `Error`, `Fault`.
  init(simctl messageType: String) {
    self =
      switch messageType {
      case "Debug": .debug
      case "Info": .info
      case "Error": .error
      case "Fault": .fault
      default: .notice
      }
  }
}

extension Date {
  /// The timestamps simctl's tools print: `2026-10-03 12:44:16.158324+1000` (log) or
  /// `2026-10-03 12:44:16.3111 +1000` (crash reports).
  init?(simctlTimestamp: String) {
    var text = simctlTimestamp.replacing(" +", with: "+")
      .replacing(" -", with: "-")
    guard let space = text.firstIndex(of: " ") else { return nil }
    text.replaceSubrange(space...space, with: "T")
    guard let date = try? Date.ISO8601FormatStyle(includingFractionalSeconds: true).parse(text)
    else { return nil }
    self = date
  }
}
