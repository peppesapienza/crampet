import Foundation

extension ClaudeCodeCLI {
  /// What `claude auth status` reports for Crampet's config directory.
  public struct LoginStatus: Hashable, Sendable {
    /// How Claude Code is signed in. Open-ended: a newer Claude Code may report others.
    public struct Method: RawRepresentable, Hashable, Sendable, CustomStringConvertible {
      public let rawValue: String
      public init(rawValue: String) { self.rawValue = rawValue }
      public var description: String { rawValue }

      /// A Claude subscription.
      public static let claudeAI = Self(rawValue: "claude.ai")
      /// An Anthropic Console account.
      public static let console = Self(rawValue: "console")
    }

    public let isLoggedIn: Bool
    /// `nil` when there's no login.
    public let method: Method?

    public init(isLoggedIn: Bool, method: Method?) {
      self.isLoggedIn = isLoggedIn
      self.method = method
    }

    init(statusJSON: Data) throws {
      struct Status: Decodable {
        let loggedIn: Bool
        let authMethod: String?
      }
      let status = try JSONDecoder().decode(Status.self, from: statusJSON)
      isLoggedIn = status.loggedIn
      method = status.authMethod.flatMap { $0 == "none" ? nil : Method(rawValue: $0) }
    }
  }
}
