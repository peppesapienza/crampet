import CrampetPrimitives
import CrampetProjects
import Foundation

/// Secrets from the process environment: `CRAMPET_SECRET_<NAME>` holds `${secrets.NAME}`. How CI
/// passes them, and how a local run overrides the project's file for once (D39).
///
/// An empty variable counts as unset: CI systems expand a secret they don't have to "".
public struct EnvSecretProvider: SecretProvider {
  public static let prefix = "CRAMPET_SECRET_"

  /// The values by secret name: only the environment's `CRAMPET_SECRET_*` variables, so nothing
  /// else from the environment is kept.
  private let values: [String: String]

  public init(environment: [String: String] = ProcessInfo.processInfo.environment) {
    var values: [String: String] = [:]
    for (key, value) in environment where key.hasPrefix(Self.prefix) && !value.isEmpty {
      let name = key.droppingSecretPrefix
      // `CRAMPET_SECRET_` alone, or `CRAMPET_SECRET_1PIN`, is no `${secrets.NAME}`.
      if name.isSecretName { values[name] = value }
    }
    self.values = values
  }

  /// The secrets the environment has, by name.
  public var names: [String] { values.keys.sorted() }

  /// The environment variable that holds the secret `name`.
  public static func variable(for name: String) -> String { prefix + name }

  public func secret(_ name: String) async throws -> String {
    guard let value = value(name) else {
      throw CrampetError(
        code: .secretNotFound, message: "No secret \(name) in the environment",
        hint: "Set \(Self.variable(for: name))")
    }
    return value
  }

  func value(_ name: String) -> String? { values[name] }
}

extension EnvSecretProvider: CustomStringConvertible, CustomDebugStringConvertible,
  CustomReflectable
{
  /// Names only, so logs and test failures can't leak a value.
  public var description: String { "EnvSecretProvider(names: \(names))" }
  public var debugDescription: String { description }
  public var customMirror: Mirror { Mirror(self, children: ["names": names]) }
}

extension String {
  /// The secret name a `CRAMPET_SECRET_<NAME>` variable is for; the string itself without the
  /// prefix. May not be a secret name (`isSecretName`).
  var droppingSecretPrefix: String {
    hasPrefix(EnvSecretProvider.prefix) ? String(dropFirst(EnvSecretProvider.prefix.count)) : self
  }
}
