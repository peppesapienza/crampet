import CrampetPrimitives
import Foundation

/// A project this machine has opened: its identity (D36) and where it was last seen.
public struct KnownProject: Sendable, Hashable {
  public let id: ProjectID
  /// The project's root folder when it was last opened; a project that moves keeps its id.
  public let root: URL
  public let seenAt: Date

  public init(id: ProjectID, root: URL, seenAt: Date) {
    self.id = id
    self.root = root
    self.seenAt = seenAt
  }
}

/// The projects this machine knows, for the app's sidebar and for run history, which points to
/// them. Implemented by Persistence; only Engine writes to it.
public protocol ProjectRepository: Sendable {
  /// Records that `project` was opened at `root`, adding it or updating where it is.
  func record(_ project: ProjectID, root: URL, at date: Date) async throws

  /// The known projects, most recently seen first.
  func projects() async throws -> [KnownProject]
}
