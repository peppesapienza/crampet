import Foundation

/// What an `Engine` is built from (D44): where this machine's store is, and the process
/// environment. The app and the CLI use the defaults; tests pass a temporary store and environment.
///
/// It names no secret provider: since D40 a run's secrets depend on its environment, so Engine
/// builds the provider per run from `environment`.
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

  var index: URL { store.appending(path: "crampet.sqlite") }
  /// This machine's `MachineSettings`.
  var settings: URL { store.appending(path: "settings.json") }
  /// The CrampetDriver build cache that runs and `doctor` share (D55).
  var driverCache: URL { store.appending(path: "driver", directoryHint: .isDirectory) }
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
