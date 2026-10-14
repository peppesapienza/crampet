import CrampetPrimitives
import CrampetSecrets
import Foundation

// A project's secrets (D39): `CRAMPET_SECRET_<NAME>` first, then `.crampet/secrets.env`. These
// use cases return names, never values: values are read only by the runner and `fill_secret`
// (boundary 7). They touch no actor state, so their file I/O runs off the actor.

extension Engine {
  /// Adds the secrets of the dotenv file at `file` to the project's `.crampet/secrets.env`,
  /// replacing those with the same names. The file is written owner-only and gitignored.
  ///
  /// - Parameter project: a folder in the project: its root, or one below it.
  /// - Returns: the names imported.
  /// - Throws: `INVALID_ARGS` when `project` is in no project or there's no `file`;
  ///   `CONFIG_INVALID` when a file isn't dotenv (see `SecretsFile.importSecrets(from:)`).
  @concurrent
  public nonisolated func importSecrets(from file: URL, project: URL) async throws -> [String] {
    try secrets(of: project).file.importSecrets(from: file)
  }

  /// The secrets a run of the project can use, by name, and where each one's value comes from.
  ///
  /// - Parameter project: a folder in the project: its root, or one below it.
  /// - Throws: `INVALID_ARGS` when `project` is in no project; `CONFIG_INVALID` when its
  ///   `secrets.env` isn't dotenv.
  @concurrent
  public nonisolated func secrets(project: URL) async throws -> [SecretSummary] {
    try secrets(of: project).sources().sorted { $0.key < $1.key }.map { name, sources in
      SecretSummary(name: name, sources: sources.map(SecretSummary.Source.init))
    }
  }

  /// The project's secrets, as a run resolves them.
  private nonisolated func secrets(of project: URL) throws -> ProjectSecrets {
    let location = try ProjectLocation(containing: project)
    return ProjectSecrets(
      environment: environment, file: SecretsFile(directory: location.directory))
  }
}

/// A secret a project's runs can use: its name and where its value is, never the value.
public struct SecretSummary: Sendable, Hashable {
  /// Where a secret's value can be (D39).
  public enum Source: Sendable, Hashable {
    /// `CRAMPET_SECRET_<NAME>` in the environment.
    case environment
    /// The project's `.crampet/secrets.env`.
    case file
  }

  public let name: String
  /// Every place that has a value, in lookup order: a run uses the first.
  public let sources: [Source]

  public init(name: String, sources: [Source]) {
    self.name = name
    self.sources = sources
  }
}

extension SecretSummary.Source {
  init(_ source: ProjectSecrets.Source) {
    self =
      switch source {
      case .environment: .environment
      case .file: .file
      }
  }
}
