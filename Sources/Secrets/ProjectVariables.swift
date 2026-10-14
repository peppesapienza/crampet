import CrampetPrimitives
import CrampetProjects
import Foundation

/// An environment's `${vars.NAME}` values as Engine resolves them (D40): the env var `NAME` first
/// (a pipeline, or a one-off override), then the environment's `.crampet/env/<name>.env`. Only the
/// names the environment declares under `vars:` are read, so a flow can't read any other env var
/// (a CI token would end up in logs: variables aren't redacted). `--var` overrides both.
public struct ProjectVariables: Sendable {
  /// Where a variable's value can be, in lookup order.
  public enum Source: Sendable, Hashable, CaseIterable {
    /// `NAME` in the process environment.
    case environment
    /// The environment's `.crampet/env/<name>.env`.
    case file
  }

  public let file: EnvironmentFile
  /// The declared variables the process environment sets; an empty one is unset.
  private let environment: [String: String]

  public init(
    file: EnvironmentFile, environment: [String: String] = ProcessInfo.processInfo.environment
  ) {
    self.file = file
    let declared = Set(file.declaration.vars)
    self.environment = environment.filter { declared.contains($0.key) && !$0.value.isEmpty }
  }

  /// The value of every declared variable that has one.
  ///
  /// - Throws: `CONFIG_INVALID` when the file isn't dotenv or holds an undeclared name.
  public func values() throws -> [String: String] {
    try file.variables().merging(environment) { $1 }
  }

  /// Every declared variable's name, and the sources with a value for it in lookup order: a run
  /// uses the first. None when nothing sets it.
  public func sources() throws -> [String: [Source]] {
    let inFile = Set(try file.names().variables)
    func has(_ name: String, in source: Source) -> Bool {
      switch source {
      case .environment: environment[name] != nil
      case .file: inFile.contains(name)
      }
    }
    return Dictionary(
      uniqueKeysWithValues: file.declaration.vars.map { name in
        (name, Source.allCases.filter { has(name, in: $0) })
      })
  }
}
