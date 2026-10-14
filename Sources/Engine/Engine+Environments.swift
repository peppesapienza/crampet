import CrampetPrimitives
import CrampetProjects
import CrampetSecrets
import Foundation

// A project's environments (D39–D41): the names of the variables and secrets each one gives, and
// its gitignored `.crampet/env/<name>.env`. These use cases return names, never values: values
// are read only by the runner and `fill_secret` (boundary 7). They touch no actor state, so their
// file I/O runs off the actor.

extension Engine {
  /// Adds the entries of the dotenv file at `file` to the environment's `.crampet/env/<name>.env`,
  /// replacing those with the same names. The file is written owner-only and gitignored.
  ///
  /// - Parameters:
  ///   - environment: An environment `crampet.yaml` declares.
  ///   - project: A folder in the project: its root, or one below it.
  /// - Returns: The names imported, as the file writes them (`SECRET_` for a secret).
  /// - Throws: `INVALID_ARGS` when `project` is in no project, `environment` isn't declared or
  ///   there's no `file`; `CONFIG_INVALID` when `crampet.yaml` doesn't read, a file isn't dotenv
  ///   or `file` holds a name the environment doesn't declare (see
  ///   `EnvironmentFile.importValues(from:)`).
  @concurrent
  public nonisolated func importEnvironment(
    from file: URL, into environment: String, project: URL
  ) async throws -> [String] {
    try self.file(of: environment, in: ProjectLocation(containing: project))
      .importValues(from: file)
  }

  /// The variables and secrets a run in `environment` can use, by name, and where each one's
  /// value comes from. Without an environment, only the `SECRET_<NAME>` env vars.
  ///
  /// - Parameters:
  ///   - environment: An environment `crampet.yaml` declares; `nil` for none.
  ///   - project: A folder in the project: its root, or one below it.
  /// - Throws: As `importEnvironment(from:into:project:)`, apart from the file to import.
  @concurrent
  public nonisolated func values(of environment: String?, project: URL) async throws
    -> [ValueSummary]
  {
    let location = try ProjectLocation(containing: project)
    let file = try environment.map { try self.file(of: $0, in: location) }
    let secrets = try ProjectSecrets(file: file, environment: self.environment).sources()
      .map { ValueSummary(name: $0, kind: .secret, sources: $1.map(ValueSummary.Source.init)) }
    let variables = try file.map {
      try ProjectVariables(file: $0, environment: self.environment).sources().map {
        ValueSummary(name: $0, kind: .variable, sources: $1.map(ValueSummary.Source.init))
      }
    }
    return (secrets + (variables ?? [])).sorted { $0.name < $1.name }
  }

  /// The file of `environment`, which the project's `crampet.yaml` must declare.
  private nonisolated func file(of environment: String, in location: ProjectLocation) throws
    -> EnvironmentFile
  {
    EnvironmentFile(
      directory: location.directory, environment: environment,
      declaration: try location.config().environment(named: environment))
  }
}

/// A variable or secret a run can use: its name and where its value is, never the value.
public struct ValueSummary: Sendable, Hashable {
  public enum Kind: Sendable, Hashable {
    /// `${vars.NAME}`, logged.
    case variable
    /// `${secrets.NAME}`, never logged.
    case secret
  }

  /// Where a value can be (D39, D40).
  public enum Source: Sendable, Hashable {
    /// The process environment: `NAME` for a variable, `SECRET_NAME` for a secret.
    case environment
    /// The environment's `.crampet/env/<name>.env`.
    case file
  }

  public let name: String
  public let kind: Kind
  /// Every place that has a value, in lookup order: a run uses the first. Empty when the
  /// environment declares it and nothing sets it.
  public let sources: [Source]

  public init(name: String, kind: Kind, sources: [Source]) {
    self.name = name
    self.kind = kind
    self.sources = sources
  }
}

extension ValueSummary.Source {
  init(_ source: ProjectSecrets.Source) {
    self =
      switch source {
      case .environment: .environment
      case .file: .file
      }
  }

  init(_ source: ProjectVariables.Source) {
    self =
      switch source {
      case .environment: .environment
      case .file: .file
      }
  }
}
