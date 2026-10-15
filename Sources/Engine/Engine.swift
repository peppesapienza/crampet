// Engine (module CrampetEngine, application layer): use cases, sessions as state machines, event logs,
// budgets and policies, and composition of contexts with adapters. The app and CLI call only this.
// May depend on every other module. See docs/08-interfaces.md §3.
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import Foundation

/// The application layer's façade: the app and the CLI call only this (boundary 1).
///
/// Use cases are grouped by topic in `Engine+<Topic>.swift`: projects and their flows, environments.
/// Those that only read or write files run off the actor; the actor keeps the index, which it
/// opens on first use (D44). A project's use cases take the `Project` that opening it returned: a
/// checkout, named by its folder, as the same `ProjectID` is every clone's and worktree's (D45).
public actor Engine {
  public nonisolated let configuration: EngineConfiguration
  /// `crampet.sqlite`, once a use case needed it.
  private var openedIndex: IndexStore?

  public init(configuration: EngineConfiguration = EngineConfiguration()) {
    self.configuration = configuration
  }

  /// The process environment (`EngineConfiguration.environment`).
  nonisolated var environment: [String: String] { configuration.environment }

  /// The index, opened (and migrated) the first time it's needed.
  ///
  /// - Throws: `STORAGE_FAILED` when it can't be opened.
  func index() throws -> IndexStore {
    if let openedIndex { return openedIndex }
    let index = try IndexStore(at: configuration.index)
    openedIndex = index
    return index
  }

  /// Records in the index that `project` was opened where it is now, for the projects this
  /// machine knows. Best effort: the index can be rebuilt (D37), and a store that can't be written
  /// (a read-only home on a CI runner, a write that waits out the busy timeout) mustn't stop a
  /// project from opening. A use case that needs the row, such as a run, records it and fails
  /// there.
  func opened(_ project: Project) async {
    try? await SQLiteProjectRepository(store: index()).record(
      project.id, root: project.root, at: .now)
  }
}

extension Engine: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
  public nonisolated var description: String { "Engine(\(configuration))" }
  public nonisolated var debugDescription: String { description }
  public nonisolated var customMirror: Mirror {
    Mirror(self, children: ["configuration": configuration])
  }
}
