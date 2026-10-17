import CrampetPrimitives
import CrampetProjects
import Foundation

/// A run's secrets as Engine resolves them (D39, D40): `SECRET_<NAME>` from the process environment
/// first (a pipeline, or a one-off override), then the selected environment's
/// `.crampet/env/<name>.env`. A run without an environment has only the env vars.
public struct ProjectSecrets: SecretProvider {
  /// Where a secret's value can be, in lookup order.
  public enum Source: Sendable, Hashable, CaseIterable {
    /// `SECRET_<NAME>` in the process environment.
    case environment
    /// The environment's `.crampet/env/<name>.env`.
    case file
  }

  public let environment: EnvSecretProvider
  /// `nil` for a run without an environment.
  public let file: EnvironmentFile?

  public init(environment: EnvSecretProvider, file: EnvironmentFile?) {
    self.environment = environment
    self.file = file
  }

  public init(
    file: EnvironmentFile?, environment: [String: String] = ProcessInfo.processInfo.environment
  ) {
    self.init(environment: EnvSecretProvider(environment: environment), file: file)
  }

  public func secret(_ name: String) async throws -> String {
    for source in Source.allCases {
      if let value = try value(name, in: source) { return value }
    }
    let variable = EnvSecretProvider.variable(for: name)
    throw CrampetError(
      code: .secretNotFound, message: "No secret \(name)",
      hint: file.map {
        "Set \(variable), or add \(variable)=… to \($0.url.path(percentEncoded: false))"
      } ?? "Set \(variable), or select an environment whose file has it with --env")
  }
}

extension ProjectSecrets {
  /// Every secret's name, and the sources with a value for it in lookup order: a run uses the
  /// first. A secret the environment declares and nothing sets has none. Names only, never
  /// values.
  public func sources() throws -> [String: [Source]] {
    var sources = Dictionary(
      uniqueKeysWithValues: (file?.declaration.secrets ?? []).map { ($0, [Source]()) })
    for source in Source.allCases {
      for name in try names(in: source) { sources[name, default: []].append(source) }
    }
    return sources
  }

  /// The value of every secret it has, by name: what a session's log redacts (D43), whichever
  /// step types one.
  ///
  /// - Throws: `CONFIG_INVALID` when the environment's file isn't dotenv.
  public func values() throws -> [String: String] {
    var values: [String: String] = [:]
    for name in try sources().keys {
      for source in Source.allCases {
        if let found = try value(name, in: source) {
          values[name] = found
          break
        }
      }
    }
    return values
  }

  private func value(_ name: String, in source: Source) throws -> String? {
    switch source {
    case .environment: environment.value(name)
    case .file: try file?.secret(name)
    }
  }

  private func names(in source: Source) throws -> [String] {
    switch source {
    case .environment: environment.names
    case .file: try file?.names().secrets ?? []
    }
  }
}

extension ProjectSecrets: CustomStringConvertible, CustomDebugStringConvertible,
  CustomReflectable
{
  /// Names and places only, so logs and test failures can't leak a value.
  public var description: String {
    let file = self.file.map(String.init(describing:)) ?? "none"
    return "ProjectSecrets(environment: \(environment), file: \(file))"
  }
  public var debugDescription: String { description }
  public var customMirror: Mirror {
    Mirror(self, children: ["environment": environment, "file": file as Any])
  }
}
