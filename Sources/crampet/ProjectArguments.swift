import ArgumentParser
import Foundation

/// `[path]`, for the commands that look at a folder before it's a project, or make it one.
struct FolderArgument: ParsableArguments {
  @Argument(help: "The app's folder: the repository root.", completion: .directory)
  var path = "."

  var url: URL { URL(filePath: path, directoryHint: .isDirectory).absoluteURL }
}
