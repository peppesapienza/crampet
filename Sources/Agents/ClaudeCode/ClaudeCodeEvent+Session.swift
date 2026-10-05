extension ClaudeCodeEvent {
  /// What `system/init` reports about the session.
  public struct Session: Hashable, Sendable {
    /// An MCP server's connection status. Open-ended: a newer Claude Code may report others.
    public struct MCPServerStatus: RawRepresentable, Hashable, Sendable, CustomStringConvertible {
      public let rawValue: String
      public init(rawValue: String) { self.rawValue = rawValue }
      public var description: String { rawValue }

      public static let connected = Self(rawValue: "connected")
      public static let failed = Self(rawValue: "failed")
      public static let needsAuth = Self(rawValue: "needs-auth")
      public static let pending = Self(rawValue: "pending")
    }

    public let id: String
    public let model: ClaudeModel?
    public let version: String?
    /// Every tool the model can call, e.g. `mcp__crampet__observe`.
    public let tools: [String]
    /// MCP server name → status.
    public let mcpServers: [String: MCPServerStatus]
    public let capabilities: [String]
    /// Loaded plugins by name; with Crampet's own config directory only Claude Code's built-in
    /// ones.
    public let plugins: [String]
    /// Where the API key came from (`ANTHROPIC_API_KEY`, `none`, …).
    public let apiKeySource: String?

    /// Whether the MCP server `name` connected.
    public func isConnected(_ name: String) -> Bool { mcpServers[name] == .connected }
  }
}
