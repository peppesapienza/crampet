import CrampetProjects
import Foundation

/// Opens the project a folder is in. `Engine` conforms; previews and tests pass fakes.
public protocol ProjectOpening: Sendable {
  /// - Throws: A `CrampetError` when `folder` is in no project or its `crampet.yaml` doesn't read.
  func openProject(at folder: URL) async throws -> Project
}
