import CrampetDevice
import CrampetDeviceIOS
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import CrampetSecrets
import Foundation

// Projects and their flows (D45). Opening a project is cheap: it reads `crampet.yaml` and records
// where the project is; inspecting, which asks `xcodebuild`, is a call of its own. Later calls take
// the `Project` opening returned, with its config as it was opened (open it again to see an edit).
// Flow files are read afresh on every call: they're the source of truth.

extension Engine {
  /// Opens the project `folder` is in: the checkout the project's other calls take. Records it in the
  /// index (best effort), which knows each project by id at the folder it was last opened in.
  ///
  /// - Parameter folder: A folder in the project: its root, or one below it.
  /// - Throws: `INVALID_ARGS` when `folder` is in no project or it has no `crampet.yaml`;
  ///   `CONFIG_INVALID` when that doesn't read.
  @concurrent
  public nonisolated func openProject(at folder: URL) async throws -> Project {
    let project = try ProjectFolder(containing: folder).project()
    await opened(project)
    return project
  }

  /// The projects this machine has opened, the most recent 20 first, at the folder each was last
  /// opened in; those whose folder no longer holds `.crampet` are left out. Folders are checked
  /// only until there are 20, as one on an unmounted volume can take seconds to answer. Best
  /// effort like recording is: an index that can't be read is no recent projects.
  public func recentProjects() async -> [KnownProject] {
    guard let known = try? await SQLiteProjectRepository(store: index()).projects() else {
      return []
    }
    return Array(known.lazy.filter(\.holdsCrampet).prefix(20))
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

  /// `crampet init`: inspects `root`, then makes it a project, as `initProject(at:target:device:)`
  /// does, with the app `scheme` and `bundleID` choose (`ProjectDescriptor.target`). A folder
  /// that's already a project is refused before `xcodebuild` is asked anything.
  ///
  /// - Throws: As `inspect(at:)` and `ProjectDescriptor.target(scheme:bundleID:)`; as
  ///   `initProject(at:target:device:)`.
  @concurrent
  public nonisolated func initProject(
    at root: URL, scheme: String? = nil, bundleID: String? = nil, device model: String? = nil
  ) async throws -> Project {
    try ProjectFolder(root: root).checkCanCreate()
    let target = try await inspect(at: root).target(scheme: scheme, bundleID: bundleID)
    return try await initProject(at: root, target: target, device: model)
  }

  /// Makes `root` a project that tests `target` (one of `inspect(at:)`'s), with a new id and the
  /// device pinned with its runtime (D49): the `model` simulator, by default the newest iPhone.
  ///
  /// - Throws: `DEVICE_NOT_FOUND` when no available simulator is a `model` (or an iPhone); as
  ///   `initProject(at:config:)`.
  @concurrent
  public nonisolated func initProject(
    at root: URL, target: AppTarget, device model: String? = nil
  ) async throws -> Project {
    try ProjectFolder(root: root).checkCanCreate()
    let available = try await adapters.on(target.platform).devices.list()
    guard let device = available.newest(model: model) else {
      throw CrampetError(
        code: .deviceNotFound,
        message: model.map { "No available simulator is a `\($0)`" }
          ?? "No iPhone simulator is available",
        hint: available.availableHint)
    }
    let config =
      switch target {
      case .ios(let ios):
        try ProjectConfig(
          id: ProjectID(rawValue: UUID().uuidString), targets: .init(ios: ios),
          device: .init(ios: .init(pinning: device)))
      }
    return try await initProject(at: root, config: config)
  }

  /// Makes `role` run on `program` with `model` (`nil`: the defaults) in the project's
  /// `crampet.yaml`, which is read afresh and written back in canonical form, its comments lost
  /// (O4). Its budget stays.
  ///
  /// - Returns: The project with the new config.
  /// - Throws: As `openProject(at:)` when the file doesn't read; `INTERNAL` when it can't be written.
  @concurrent
  public nonisolated func setAgent(
    _ role: ProjectConfig.AgentRole, program: ProjectConfig.AgentProgram?, model: String?,
    in project: Project
  ) async throws -> Project {
    let folder = ProjectFolder(root: project.root)
    let current = try folder.project().config
    let model = model?.trimmingCharacters(in: .whitespaces)
    let config = current.replacing(
      agents: current.agents.setting(
        role, program: program, model: model?.isEmpty == true ? nil : model))
    try folder.save(config)
    return Project(root: folder.root, config: config)
  }

  /// What the folder `root` holds: the kind of app, why, and for a native iOS app the apps its
  /// schemes build. Asks `xcodebuild` about each scheme, so it takes seconds; an unsupported kind is
  /// a finding, not an error.
  ///
  /// - Throws: `INVALID_ARGS` when `root` isn't a folder; `TIMEOUT` when the schemes take too
  ///   long; `TOOLCHAIN_MISSING` or `PROCESS_FAILED` when `xcodebuild` doesn't answer.
  @concurrent
  public nonisolated func inspect(at root: URL) async throws -> ProjectDescriptor {
    try await ProjectInspector(xcode: adapters.xcode).inspect(root.standardizedFileURL)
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

  nonisolated func library(of project: Project) async throws -> FlowLibrary {
    try project.folder.checkExists()
    return try await project.folder.flows.library()
  }
}

extension Project {
  var folder: ProjectFolder { ProjectFolder(root: root) }
}

extension KnownProject {
  fileprivate var holdsCrampet: Bool {
    var isFolder: ObjCBool = false
    let path = ProjectFolder(root: root).directory.path(percentEncoded: false)
    return FileManager.default.fileExists(atPath: path, isDirectory: &isFolder)
      && isFolder.boolValue
  }
}
