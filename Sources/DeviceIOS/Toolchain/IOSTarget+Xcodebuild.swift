import CrampetProjects
import Foundation

extension ProjectConfig.IOSTarget.Container {
  /// `-project <path>` or `-workspace <path>`, resolved against the repository root.
  func xcodebuildArguments(root: URL) -> [String] {
    let flag =
      switch self {
      case .project: "-project"
      case .workspace: "-workspace"
      }
    return [flag, root.appending(path: path).path(percentEncoded: false)]
  }
}
