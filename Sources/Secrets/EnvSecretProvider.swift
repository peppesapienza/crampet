import CrampetPrimitives
import CrampetProjects
import Foundation

/// Secrets from the process environment: `SECRET_<NAME>` holds `${secrets.NAME}`. How a pipeline
/// passes them, and how a local run overrides the environment's file for once (D39, D40). The
/// prefix is the allow-list: no other env var is read as a secret.
///
/// An empty variable counts as unset: CI systems expand a secret they don't have to "".
public struct EnvSecretProvider: SecretProvider {
  public static let prefix = EnvironmentFile.secretPrefix

  /// The values by secret name: only the environment's `SECRET_*` variables, so nothing else from
  /// the environment is kept.
  private let values: [String: String]

  public init(environment: [String: String] = ProcessInfo.processInfo.environment) {
    var values: [String: String] = [:]
    for (key, value) in environment where key.hasPrefix(Self.prefix) && !value.isEmpty {
      let name = key.droppingSecretPrefix
      // `SECRET_` alone, or `SECRET_1PIN`, is no `${secrets.NAME}`.
      if name.isVariableName { values[name] = value }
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
