// Engine (module CrampetEngine, application layer): use cases, sessions as state machines, event logs,
// budgets and policies, and composition of contexts with adapters. The app and CLI call only this.
// May depend on every other module. See docs/08-interfaces.md §3.
import Foundation

/// The application layer's façade: the app and the CLI call only this (boundary 1).
///
/// So far it has the environment use cases (`Engine+Environments.swift`); `EngineConfiguration`
/// and the project use cases come with #12.
public actor Engine {
  /// The process environment, where a pipeline passes an environment's values: `SECRET_<NAME>`
  /// and the declared `vars` override the environment's file (D39, D40). It may hold secrets, so
  /// the engine prints and dumps without it.
  let environment: [String: String]

  /// - Parameter environment: the process environment; tests pass their own.
  public init(environment: [String: String] = ProcessInfo.processInfo.environment) {
    self.environment = environment
  }
}

extension Engine: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
  public nonisolated var description: String { "Engine" }
  public nonisolated var debugDescription: String { description }
  public nonisolated var customMirror: Mirror { Mirror(self, children: [:]) }
}
