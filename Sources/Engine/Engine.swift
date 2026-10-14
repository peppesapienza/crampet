// Engine (module CrampetEngine, application layer): use cases, sessions as state machines, event logs,
// budgets and policies, and composition of contexts with adapters. The app and CLI call only this.
// May depend on every other module. See docs/08-interfaces.md §3.
import CrampetSecrets
import Foundation

/// The application layer's façade: the app and the CLI call only this (boundary 1).
///
/// So far it has the secrets use cases (`Engine+Secrets.swift`); `EngineConfiguration` and the
/// project use cases come with #12.
public actor Engine {
  /// `CRAMPET_SECRET_<NAME>` from the process environment, which overrides a project's
  /// `.crampet/secrets.env` (D39). Keeps only those variables, and prints names only.
  let environment: EnvSecretProvider

  /// - Parameter environment: the process environment; tests pass their own.
  public init(environment: [String: String] = ProcessInfo.processInfo.environment) {
    self.environment = EnvSecretProvider(environment: environment)
  }
}
