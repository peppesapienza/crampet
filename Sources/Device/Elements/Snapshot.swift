import CrampetPrimitives
import Foundation

/// The screen at one moment: the app's tree plus system surfaces over it. `generation` scopes the
/// refs inside, so an action can tell a ref from an older snapshot.
public struct Snapshot: Codable, Sendable, Hashable {
  public let generation: Int
  public let appID: String
  public let root: ElementNode
  /// Alerts, permission prompts and the keyboard, drawn over the app by the system.
  public let system: [ElementNode]
  /// Points, in the current orientation.
  public let screen: Size
  public let takenAt: Date

  public init(
    generation: Int, appID: String, root: ElementNode, system: [ElementNode], screen: Size,
    takenAt: Date
  ) {
    self.generation = generation
    self.appID = appID
    self.root = root
    self.system = system
    self.screen = screen
    self.takenAt = takenAt
  }
}
