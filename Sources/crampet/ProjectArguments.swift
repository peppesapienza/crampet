import ArgumentParser
import CrampetEngine
import CrampetProjects
import Foundation

/// `--project`, for the commands that work on an existing project: found as git finds a repository.
struct ProjectOption: ParsableArguments {
  @Option(
    name: .long,
    help: "A folder in the project; its nearest ancestor holding .crampet is the root.",
    completion: .directory)
  var project = "."

  func open(with engine: Engine) async throws -> Project {
    try await engine.openProject(at: project.folderURL)
  }
}

/// `[path]`, for the commands that look at a folder before it's a project, or make it one.
struct FolderArgument: ParsableArguments {
  @Argument(help: "The app's folder: the repository root.", completion: .directory)
  var path = "."

  var url: URL { path.folderURL }
}

extension String {
  /// This command-line path as an absolute folder URL, relative to the current directory.
  fileprivate var folderURL: URL { URL(filePath: self, directoryHint: .isDirectory).absoluteURL }
}
