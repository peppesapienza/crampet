import Foundation

/// What an `Engine` is built from (D44): where this machine's store is, and the process
/// environment. The app and the CLI use the defaults; tests pass a temporary store and their own
/// environment.
///
/// It names no secret provider: since D40 a run's secrets depend on its environment
/// (`SECRET_<NAME>` env vars, then `.crampet/env/<name>.env`), so Engine builds the provider per
/// run from `environment`. The agent backend joins it when `AgentBackend` exists.
public struct EngineConfiguration: Sendable {
  /// `~/Library/Application Support/Crampet`.
  public static var defaultStore: URL {
    URL.applicationSupportDirectory.appending(path: "Crampet", directoryHint: .isDirectory)
  }

  /// The folder of this machine's store (docs/02-architecture.md §5): `crampet.sqlite`, the
  /// sessions' folders and the build caches. Nothing is created until it's written to.
  public let store: URL
  /// The process environment, where a pipeline passes an environment's values: `SECRET_<NAME>`
  /// and the declared `vars` override the environment's file (D39, D40). It may hold secrets, so
  /// the configuration prints and dumps without it.
  public let environment: [String: String]

  public init(
    store: URL = defaultStore,
    environment: [String: String] = ProcessInfo.processInfo.environment
  ) {
    self.store = store
    self.environment = environment
  }

  /// The index of projects and runs (D37).
  var index: URL { store.appending(path: "crampet.sqlite") }
}

extension EngineConfiguration: CustomStringConvertible, CustomDebugStringConvertible,
  CustomReflectable
{
  public var description: String {
    "EngineConfiguration(store: \(store.path(percentEncoded: false)))"
  }
  public var debugDescription: String { description }
  public var customMirror: Mirror { Mirror(self, children: ["store": store]) }
}
