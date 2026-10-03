import Foundation

/// One line of an app's log, as the platform's logging system recorded it.
public struct LogLine: Codable, Sendable, Hashable {
  public enum Level: String, Codable, Sendable, Hashable, Comparable {
    case debug
    case info
    /// The default level (os_log's `default`, Android's `I`/`W` mapped by the adapter).
    case notice
    case error
    case fault

    public static func < (lhs: Level, rhs: Level) -> Bool {
      lhs.rank < rhs.rank
    }

    private var rank: Int {
      switch self {
      case .debug: 0
      case .info: 1
      case .notice: 2
      case .error: 3
      case .fault: 4
      }
    }
  }

  public let date: Date
  public let level: Level
  public let subsystem: String?
  public let category: String?
  public let message: String
  /// Logged by the platform's own frameworks inside the app's process (UIKit, networking…), not
  /// by the app's code.
  public let isSystem: Bool

  public init(
    date: Date, level: Level, subsystem: String?, category: String?, message: String,
    isSystem: Bool
  ) {
    self.date = date
    self.level = level
    self.subsystem = subsystem
    self.category = category
    self.message = message
    self.isSystem = isSystem
  }
}
