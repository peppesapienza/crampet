import CrampetPrimitives
import CrampetProjects
import Foundation

/// Where a project's files are: the root folder, and the `.crampet` folder in it.
struct ProjectLocation {
  let root: URL

  /// The project's `.crampet` folder.
  var directory: URL { root.appending(path: ".crampet", directoryHint: .isDirectory) }

  /// The project's `.crampet/crampet.yaml`.
  ///
  /// - Throws: `INVALID_ARGS` when there's none; `CONFIG_INVALID` when it doesn't read.
  func config() throws -> ProjectConfig {
    let url = directory.appending(path: "crampet.yaml")
    guard FileManager.default.fileExists(atPath: url.path(percentEncoded: false)) else {
      throw CrampetError(
        code: .invalidArguments,
        message: "No crampet.yaml in \(directory.path(percentEncoded: false))",
        hint: "Run `crampet init` in the project's root")
    }
    let text: String
    do {
      text = try String(contentsOf: url, encoding: .utf8)
    } catch {
      throw CrampetError(
        code: .internal,
        message: "Couldn't read \(url.path(percentEncoded: false)): \(error.localizedDescription)")
    }
    return try ProjectConfig(yaml: text, source: ".crampet/crampet.yaml")
  }

  /// The project `folder` is in: the nearest folder, `folder` or one of its parents, that holds a
  /// `.crampet` folder (or a link to one), as git finds a repository.
  ///
  /// - Throws: `INVALID_ARGS` when there's none.
  init(containing folder: URL) throws {
    let ancestors = sequence(first: folder.standardizedFileURL) { candidate in
      // Standardized, or the parent of `/` is `/../`, and the walk never ends.
      let parent = candidate.deletingLastPathComponent().standardizedFileURL
      return parent.path(percentEncoded: false) == candidate.path(percentEncoded: false)
        ? nil : parent
    }
    guard let location = ancestors.lazy.map(ProjectLocation.init(root:)).first(where: \.exists)
    else {
      throw CrampetError(
        code: .invalidArguments,
        message: "No Crampet project at \(folder.path(percentEncoded: false)) or above it",
        hint: "Pass a folder in the project, or run `crampet init` in its root")
    }
    self = location
  }

  private init(root: URL) {
    self.root = root
  }

  /// Whether `directory` is a folder, or a link to one.
  private var exists: Bool {
    var isDirectory: ObjCBool = false
    return FileManager.default.fileExists(
      atPath: directory.path(percentEncoded: false), isDirectory: &isDirectory)
      && isDirectory.boolValue
  }
}
