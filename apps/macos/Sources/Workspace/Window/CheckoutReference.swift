import CrampetProjects
import Foundation

/// What a project window is keyed by: one window per checkout (D60), and a `Project` is a checkout
/// (D45). macOS restores it with the window.
public struct CheckoutReference: Hashable, Codable, Sendable {
  /// The checkout's root: the folder holding `.crampet/`.
  public let folder: URL

  public init(folder: URL) {
    self.folder = folder
  }

  /// Keyed by the project's root, not the folder the user picked, so any folder inside one
  /// checkout focuses the same window.
  public init(_ project: Project) {
    self.init(folder: project.root)
  }

  public var name: String { folder.lastPathComponent }
}
