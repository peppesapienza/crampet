import CrampetPrimitives
import Foundation

/// A Crampet project: a folder holding `.crampet/crampet.yaml` (docs/03-domain-model.md, Projects).
/// Opening one is cheap (D45): it reads the config and nothing else. What the folder holds, which
/// takes `xcodebuild` to tell, is `ProjectInspector`'s separate answer.
public struct Project: Sendable, Hashable {
  /// The folder that holds `.crampet/`.
  public let root: URL
  /// `.crampet/crampet.yaml`, as it was when the project was opened.
  public let config: ProjectConfig

  public init(root: URL, config: ProjectConfig) {
    self.root = root
    self.config = config
  }

  /// `crampet.yaml`'s `project.id`: the same on every clone, machine and CI runner (D36).
  public var id: ProjectID { config.id }
}
