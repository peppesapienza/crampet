import Foundation

/// A crash of the app under test, as the platform reported it.
public struct CrashReport: Codable, Sendable, Hashable {
  /// The full report, kept as evidence.
  public let file: URL
  public let appID: String
  public let date: Date
  /// e.g. `EXC_BREAKPOINT (SIGTRAP)`.
  public let exception: String?
  /// Why it stopped: the runtime's message (`Fatal error: …`) when the report has one, otherwise
  /// the termination reason (`Trace/BPT trap: 5`). iOS simulator reports never have the message:
  /// Swift writes it to the app's log (`appLogs`).
  public let reason: String?
  /// The top of the crashed thread, innermost first: `symbol (image)`.
  public let frames: [String]

  public init(
    file: URL, appID: String, date: Date, exception: String?, reason: String?, frames: [String]
  ) {
    self.file = file
    self.appID = appID
    self.date = date
    self.exception = exception
    self.reason = reason
    self.frames = frames
  }
}
