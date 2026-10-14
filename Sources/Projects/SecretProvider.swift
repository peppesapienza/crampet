/// Where the values of a project's `${secrets.NAME}` come from (docs/02-architecture.md, Secrets;
/// D39). The runner asks only when a step types a secret or passes it to the app, and
/// `fill_secret` asks inside AgentTools, so a value never enters model context or a log
/// (boundary 7).
///
/// An implementation that holds values implements `description`, `debugDescription` and
/// `customMirror` without them.
public protocol SecretProvider: Sendable {
  /// The value of the secret `name` (`[A-Za-z_][A-Za-z0-9_]*`). Never empty.
  ///
  /// - Throws: `SECRET_NOT_FOUND` when there's none, with a hint saying where to set it.
  func secret(_ name: String) async throws -> String
}
