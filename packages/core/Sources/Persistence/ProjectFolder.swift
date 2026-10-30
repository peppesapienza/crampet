import CrampetPrimitives
import CrampetProjects
import Foundation

/// A project's checkout on disk: the root folder and the `.crampet` folder in it, which holds
/// `crampet.yaml` and `flows/` (docs/02-architecture.md §5). An environment's files under `env/`
/// are the Secrets adapter's (`EnvironmentFile`).
///
/// The root has its symbolic links resolved, so the same checkout reached through different paths
/// (`/tmp` and `/private/tmp`) is one root.
public struct ProjectFolder: Sendable, Hashable {
  public let root: URL

  /// A project's files at `root`, which needn't exist yet.
  public init(root: URL) {
    self.root = root.standardizedFileURL.resolvingSymlinksInPath()
  }

  /// The project `folder` is in: the nearest folder, itself or a parent, holding a `.crampet` folder
  /// (or a link to one), as git finds a repository. Throws `INVALID_ARGS` when there's none.
  public init(containing folder: URL) throws {
    let ancestors = sequence(first: ProjectFolder(root: folder).root) { candidate in
      // Standardized, or the parent of `/` is `/../`, and the walk never ends.
      let parent = candidate.deletingLastPathComponent().standardizedFileURL
      return parent.path(percentEncoded: false) == candidate.path(percentEncoded: false)
        ? nil : parent
    }
    guard let found = ancestors.first(where: { $0.appending(path: ".crampet").isFolder }) else {
      throw CrampetError(
        code: .invalidArguments,
        message: "No Crampet project at \(folder.path(percentEncoded: false)) or above it",
        hint: "Pass a folder in the project, or run `crampet init` in its root")
    }
    self.init(root: found)
  }

  public var directory: URL { root.appending(path: ".crampet", directoryHint: .isDirectory) }

  public var configFile: URL { directory.appending(path: "crampet.yaml") }

  /// The project's flow files, in `.crampet/flows`, which may not exist yet.
  public var flows: FlowFiles {
    FlowFiles(directory: directory.appending(path: "flows", directoryHint: .isDirectory))
  }

  /// The project here, its config read from disk (throws as `config()`).
  public func project() throws -> Project {
    Project(root: root, config: try config())
  }

  /// Reads `.crampet/crampet.yaml`. Throws `INVALID_ARGS` when there's none, `CONFIG_INVALID` when it
  /// doesn't read.
  public func config() throws -> ProjectConfig {
    guard FileManager.default.fileExists(atPath: configFile.path(percentEncoded: false)) else {
      throw CrampetError(
        code: .invalidArguments,
        message: "No crampet.yaml in \(directory.path(percentEncoded: false))",
        hint: "Run `crampet init` in the project's root")
    }
    let text: String
    do {
      text = try String(contentsOf: configFile, encoding: .utf8)
    } catch {
      throw CrampetError(
        code: .internal,
        message:
          "Couldn't read \(configFile.path(percentEncoded: false)): \(error.localizedDescription)")
    }
    return try ProjectConfig(yaml: text, source: ".crampet/crampet.yaml")
  }

  /// Checks that the project is still here before a use case reads or writes its files: a moved or
  /// deleted folder would otherwise read as a project with no flows, or get an environment's file
  /// written where the project was. Throws `INVALID_ARGS` when `.crampet` isn't a folder anymore.
  public func checkExists() throws {
    guard directory.isFolder else {
      throw CrampetError(
        code: .invalidArguments,
        message: "No Crampet project at \(root.path(percentEncoded: false)) anymore",
        hint: "If the project moved, open it again in its new folder")
    }
  }

  /// Makes this folder a project: creates `.crampet/flows/`, then writes `.crampet/crampet.yaml` in
  /// canonical form, last, so a project is there only once its config is.
  ///
  /// - Throws: `INVALID_ARGS` when `root` isn't a folder or already holds a `crampet.yaml` (one
  ///   written meanwhile included); `INTERNAL` naming the file that couldn't be written.
  public func create(_ config: ProjectConfig) throws {
    try checkCanCreate()
    let flows = flows.directory
    do {
      try FileManager.default.createDirectory(at: flows, withIntermediateDirectories: true)
    } catch {
      throw Self.writeFailed(flows, error)
    }
    do {
      try Data(config.yaml.utf8).write(to: configFile, options: .withoutOverwriting)
    } catch let error as CocoaError where error.code == .fileWriteFileExists {
      throw alreadyAProject
    } catch {
      throw Self.writeFailed(configFile, error)
    }
  }

  /// Replaces the project's `crampet.yaml` with `config` in canonical form; comments aren't kept
  /// (O4).
  ///
  /// - Throws: `INTERNAL` naming the file when it can't be written.
  public func save(_ config: ProjectConfig) throws {
    do {
      try Data(config.yaml.utf8).write(to: configFile, options: .atomic)
    } catch {
      throw Self.writeFailed(configFile, error)
    }
  }

  /// Whether `create(_:)` could make this folder a project, checked before slower work.
  ///
  /// - Throws: `INVALID_ARGS` when `root` isn't a folder or already holds a `crampet.yaml`.
  public func checkCanCreate() throws {
    guard root.isFolder else {
      throw CrampetError(
        code: .invalidArguments, message: "`\(root.path(percentEncoded: false))` isn't a folder")
    }
    guard !FileManager.default.fileExists(atPath: configFile.path(percentEncoded: false)) else {
      throw alreadyAProject
    }
  }

  private var alreadyAProject: CrampetError {
    CrampetError(
      code: .invalidArguments,
      message: "\(root.path(percentEncoded: false)) is already a Crampet project",
      hint: "Its config is .crampet/crampet.yaml: edit it, or open the project")
  }

  private static func writeFailed(_ url: URL, _ error: any Error) -> CrampetError {
    CrampetError(
      code: .internal,
      message: "Couldn't write \(url.path(percentEncoded: false)): \(error.localizedDescription)")
  }
}

extension URL {
  /// Whether this is a folder, or a link to one.
  fileprivate var isFolder: Bool {
    var isDirectory: ObjCBool = false
    return FileManager.default.fileExists(
      atPath: path(percentEncoded: false), isDirectory: &isDirectory) && isDirectory.boolValue
  }
}
