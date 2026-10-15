import CrampetDeviceIOS
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import CrampetSecrets
import Foundation

// Projects and their flows (D45). Opening a project is cheap: it reads `crampet.yaml` and records
// where the project is; inspecting, which asks `xcodebuild`, is a call of its own. Later calls take
// the `Project` opening returned: a checkout, at its folder, with its config as it was opened (open
// it again to see an edited `crampet.yaml`). Flow files are read afresh on every call: they're the
// source of truth (docs/02-architecture.md §5).

extension Engine {
  /// Opens the project `folder` is in: the checkout the project's other calls take. Records it,
  /// as far as the store can be written, in the index, which knows each project by id at the
  /// folder it was last opened in.
  ///
  /// - Parameter folder: A folder in the project: its root, or one below it. The root is the
  ///   nearest folder holding `.crampet`, as git finds a repository, with links resolved.
  /// - Throws: `INVALID_ARGS` when `folder` is in no project, or it has no `crampet.yaml`;
  ///   `CONFIG_INVALID` when that doesn't read.
  @concurrent
  public nonisolated func openProject(at folder: URL) async throws -> Project {
    let project = try ProjectFolder(containing: folder).project()
    await opened(project)
    return project
  }

  /// Makes `root` a project with `config`, whose id is the new project's (D36), and opens it:
  /// writes `.crampet/crampet.yaml` in canonical form, creates `.crampet/flows/`, and makes
  /// `.crampet/.gitignore` ignore `local/` and the environments' files.
  ///
  /// - Throws: `INVALID_ARGS` when `root` isn't a folder or already has a `crampet.yaml`;
  ///   `INTERNAL` naming a file that couldn't be written.
  @concurrent
  public nonisolated func initProject(at root: URL, config: ProjectConfig) async throws -> Project {
    let folder = ProjectFolder(root: root)
    try folder.create(config)
    try EnvironmentFile.ignore(in: folder.directory)
    let project = Project(root: folder.root, config: config)
    await opened(project)
    return project
  }

  /// What the folder `root` holds: the kind of app, why, and for a native iOS app the apps its
  /// schemes build. Asks `xcodebuild` about each scheme, so it takes seconds; an unsupported kind
  /// is a finding, not an error.
  ///
  /// - Throws: `INVALID_ARGS` when `root` isn't a folder; `TIMEOUT` when the schemes take too
  ///   long; `TOOLCHAIN_MISSING` or `PROCESS_FAILED` when `xcodebuild` doesn't answer.
  @concurrent
  public nonisolated func inspect(at root: URL) async throws -> ProjectDescriptor {
    try await ProjectInspector(xcode: XcodebuildProjectReader()).inspect(root.standardizedFileURL)
  }

  /// The project's flows, in id order, read afresh from its files.
  ///
  /// - Throws: `INVALID_ARGS` when the project's folder no longer holds `.crampet`;
  ///   `FLOW_INVALID` naming every problem when the flows don't read as a set.
  @concurrent
  public nonisolated func flows(_ project: Project) async throws -> [FlowSummary] {
    try await library(of: project).summaries
  }

  /// The project's flow `id`.
  ///
  /// - Throws: As `flows(_:)`; `INVALID_ARGS` when no flow has the id.
  @concurrent
  public nonisolated func flow(_ id: FlowID, in project: Project) async throws -> Flow {
    guard let flow = try await library(of: project).flows.first(where: { $0.id == id }) else {
      throw CrampetError(
        code: .invalidArguments, message: "No flow has the id `\(id)`",
        hint: "List the project's flows to see their ids")
    }
    return flow
  }

  /// The project's flows, read and checked as a set.
  private nonisolated func library(of project: Project) async throws -> FlowLibrary {
    try project.folder.checkExists()
    return try await project.folder.flows.library()
  }
}

extension Project {
  /// The project's files.
  var folder: ProjectFolder { ProjectFolder(root: root) }
}
