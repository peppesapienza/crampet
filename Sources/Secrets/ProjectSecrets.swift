import CrampetPrimitives
import CrampetProjects
import Foundation

/// A project's secrets as Engine resolves them, in the app and the CLI alike (D39):
/// `CRAMPET_SECRET_<NAME>` from the environment first (CI, or a one-off override), then the
/// project's `.crampet/secrets.env`.
public struct ProjectSecrets: SecretProvider {
  /// Where a secret's value can be, in lookup order.
  public enum Source: Sendable, Hashable, CaseIterable {
    /// `CRAMPET_SECRET_<NAME>` in the environment.
    case environment
    /// The project's `.crampet/secrets.env`.
    case file
  }

  public let environment: EnvSecretProvider
  public let file: SecretsFile

  public init(environment: EnvSecretProvider, file: SecretsFile) {
    self.environment = environment
    self.file = file
  }

  /// - Parameter directory: the project's `.crampet` folder.
  public init(
    directory: URL, environment: [String: String] = ProcessInfo.processInfo.environment
  ) {
    self.init(
      environment: EnvSecretProvider(environment: environment),
      file: SecretsFile(directory: directory))
  }

  public func secret(_ name: String) async throws -> String {
    for source in Source.allCases {
      if let value = try value(name, in: source) { return value }
    }
    throw CrampetError(
      code: .secretNotFound, message: "No secret \(name)",
      hint:
        "Set \(EnvSecretProvider.variable(for: name)), or add \(name)=… to "
        + file.url.path(percentEncoded: false))
  }
}

extension ProjectSecrets {
  /// Every secret's name, and the sources with a value for it in lookup order: a run uses the
  /// first. Names only, never values.
  public func sources() throws -> [String: [Source]] {
    var sources: [String: [Source]] = [:]
    for source in Source.allCases {
      for name in try names(in: source) { sources[name, default: []].append(source) }
    }
    return sources
  }

  private func value(_ name: String, in source: Source) throws -> String? {
    switch source {
    case .environment: environment.value(name)
    case .file: try file.value(name)
    }
  }

  private func names(in source: Source) throws -> [String] {
    switch source {
    case .environment: environment.names
    case .file: try file.names()
    }
  }
}

extension ProjectSecrets: CustomStringConvertible, CustomDebugStringConvertible,
  CustomReflectable
{
  /// Names and places only, so logs and test failures can't leak a value.
  public var description: String { "ProjectSecrets(environment: \(environment), file: \(file))" }
  public var debugDescription: String { description }
  public var customMirror: Mirror {
    Mirror(self, children: ["environment": environment, "file": file])
  }
}
