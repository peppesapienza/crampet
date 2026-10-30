import Foundation

extension ClaudeCodeCLI {
  /// What `claude auth status` reports for the config directory.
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

    /// A Claude plan, as `subscriptionType` names it (`max`, `pro`, …). Open-ended.
    public struct Plan: RawRepresentable, Hashable, Sendable, CustomStringConvertible {
      public let rawValue: String
      public init(rawValue: String) { self.rawValue = rawValue }
      public var description: String { rawValue }

      /// `Claude Max` for `max`: what Settings and `crampet auth status` show.
      public var title: String {
        let name = rawValue.replacing("_", with: " ").split(separator: " ")
          .map { $0.prefix(1).uppercased() + $0.dropFirst() }.joined(separator: " ")
        return name.lowercased().hasPrefix("claude") ? name : "Claude \(name)"
      }
    }

    public let isLoggedIn: Bool
    /// `nil` when there's no login.
    public let method: Method?
    /// The account's email, for display only (ADR-0017); `nil` when Claude Code doesn't say.
    public let email: String?
    public let plan: Plan?

    public init(isLoggedIn: Bool, method: Method?, email: String? = nil, plan: Plan? = nil) {
      self.isLoggedIn = isLoggedIn
      self.method = method
      self.email = email
      self.plan = plan
    }

    init(statusJSON: Data) throws {
      struct Status: Decodable {
        let loggedIn: Bool
        let authMethod: String?
        let email: String?
        let subscriptionType: String?
      }
      let status = try JSONDecoder().decode(Status.self, from: statusJSON)
      let present = { (value: String?) in value.flatMap { $0.isEmpty || $0 == "none" ? nil : $0 } }
      isLoggedIn = status.loggedIn
      method = present(status.authMethod).map(Method.init)
      email = status.loggedIn ? present(status.email) : nil
      plan = status.loggedIn ? present(status.subscriptionType).map(Plan.init) : nil
    }
  }
}
