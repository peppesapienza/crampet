import CrampetPrimitives
import CrampetProjects
import Foundation

/// A project's secrets as Engine resolves them, in the app and the CLI alike (D39):
/// `CRAMPET_SECRET_<NAME>` from the environment first (CI, or a one-off override), then the
/// project's `.crampet/secrets.env`.
public struct ProjectSecrets: SecretProvider {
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
    if let value = environment.value(name) { return value }
    if let value = try file.value(name) { return value }
    throw CrampetError(
      code: .secretNotFound, message: "No secret \(name)",
      hint:
        "Set \(EnvSecretProvider.variable(for: name)), or add \(name)=… to "
        + file.url.path(percentEncoded: false))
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
