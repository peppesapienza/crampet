import CrampetEngine
import CrampetFlows
import CrampetPersistence
import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

/// Opening, creating and inspecting projects, and reading their flows, through Engine (D45).
struct EngineProjectTests {
  static let signIn = """
    crampet: 0
    id: auth.sign-in
    name: Sign in
    intent: Sign in and land on Home
    tags: [auth, smoke]
    steps:
      - id: s1
        intent: Open the sign-in screen
        tapOn:
          selector: { id: "welcome.signIn" }

    """
  static let settings = """
    crampet: 0
    id: account.settings
    name: Open settings
    intent: Open the settings from Home
    env: [staging]
    steps:
      - id: s1
        intent: Sign in
        runFlow:
          ref: auth.sign-in

    """

  @Test func openingReadsTheConfigFromTheNearestCrampetFolder() async throws {
    let root = try TestProjects.project()
    let sources = root.appending(path: "App/Sources")
    try FileManager.default.createDirectory(at: sources, withIntermediateDirectories: true)
    let engine = try TestProjects.engine()

    let fromRoot = try await engine.openProject(at: root)
    let fromBelow = try await engine.openProject(at: sources)

    #expect(fromRoot.id == ProjectID(rawValue: TestProjects.id))
    #expect(fromRoot.root.path() == root.resolvingSymlinksInPath().path())
    #expect(fromRoot.config.targets.ios?.scheme == "App")
    #expect(fromBelow == fromRoot)
  }

  @Test func aCheckoutReachedThroughALinkIsTheSameProject() async throws {
    let root = try TestProjects.project()
    let link = try TestProjects.folder().appending(path: "linked")
    try FileManager.default.createSymbolicLink(at: link, withDestinationURL: root)
    let engine = try TestProjects.engine()

    #expect(try await engine.openProject(at: link) == engine.openProject(at: root))
  }

  @Test func aStoreThatCantBeWrittenDoesntStopOpening() async throws {
    let root = try TestProjects.project()
    // The store's folder would have to be inside a file.
    let file = try TestProjects.folder().appending(path: "not-a-folder")
    try Data().write(to: file)
    let engine = try TestProjects.engine(store: file.appending(path: "store"))

    let project = try await engine.openProject(at: root)

    #expect(try await engine.flows(project).isEmpty)
  }

  @Test func aLinkedCrampetFolderIsAProject() async throws {
    let shared = try TestProjects.project().appending(path: ".crampet")
    let root = try TestProjects.folder()
    try FileManager.default.createSymbolicLink(
      at: root.appending(path: ".crampet"), withDestinationURL: shared)

    let project = try await TestProjects.engine().openProject(at: root)

    #expect(project.id == ProjectID(rawValue: TestProjects.id))
  }

  @Test func aFolderWithoutCrampetIsNotAProject() async throws {
    let folder = try TestProjects.folder()

    let error = await #expect(throws: CrampetError.self) {
      try await TestProjects.engine().openProject(at: folder)
    }

    #expect(error?.code == .invalidArguments)
    // Nothing is created in a folder that isn't a project.
    #expect(!FileManager.default.fileExists(atPath: folder.appending(path: ".crampet").path()))
  }

  @Test func openingRecordsTheProjectInTheIndex() async throws {
    let root = try TestProjects.project()
    let store = try TestProjects.folder()

    let project = try await TestProjects.engine(store: store).openProject(at: root)

    let known = try await SQLiteProjectRepository(
      store: IndexStore(at: store.appending(path: "crampet.sqlite"))
    ).projects()
    #expect(known.map(\.id) == [project.id])
    #expect(known.first?.root.path() == project.root.path())
  }

  @Test func recentProjectsAreTheOpenedOnesThatAreStillThere() async throws {
    let engine = try TestProjects.engine()
    var roots: [URL] = []
    let ids = (0..<3).map { _ in UUID().uuidString }
    for id in ids {
      let root = try TestProjects.folder()
      let config = try ProjectConfig(
        id: ProjectID(rawValue: id),
        targets: .init(
          ios: .init(container: .project("App.xcodeproj"), scheme: "App", bundleID: "com.example")))
      _ = try await engine.initProject(at: root, config: config)
      roots.append(root)
    }
    try FileManager.default.removeItem(at: roots[0].appending(path: ".crampet"))
    // Opening again moves a project up.
    _ = try await engine.openProject(at: roots[1])

    let recent = await engine.recentProjects()

    #expect(recent.map(\.id.rawValue) == [ids[1], ids[2]])
    #expect(recent.first?.root.path() == roots[1].resolvingSymlinksInPath().path())
  }

  @Test func noProjectHasBeenOpenedYet() async throws {
    let engine = try TestProjects.engine()

    #expect(await engine.recentProjects().isEmpty)
  }

  @Test func checkoutsOfOneProjectStaySeparate() async throws {
    // Every clone and worktree has the same project.id (D36); each is its own `Project` (D45).
    let main = try TestProjects.project(flows: ["auth/sign-in.flow.yaml": Self.signIn])
    let worktree = try TestProjects.project(flows: [
      "auth/sign-in.flow.yaml": Self.signIn, "settings.flow.yaml": Self.settings,
    ])
    let engine = try TestProjects.engine()

    let first = try await engine.openProject(at: main)
    let second = try await engine.openProject(at: worktree)

    #expect(first.id == second.id)
    #expect(try await engine.flows(first).map(\.id) == ["auth.sign-in"])
    #expect(try await engine.flows(second).map(\.id) == ["account.settings", "auth.sign-in"])
  }

  @Test func aProjectWhoseFolderIsGoneIsAnError() async throws {
    let root = try TestProjects.project(flows: ["auth/sign-in.flow.yaml": Self.signIn])
    let engine = try TestProjects.engine()
    let project = try await engine.openProject(at: root)
    try FileManager.default.removeItem(at: root.appending(path: ".crampet"))

    let error = await #expect(throws: CrampetError.self) { try await engine.flows(project) }

    #expect(error?.code == .invalidArguments)
    #expect(error?.hint == "If the project moved, open it again in its new folder")
  }

  @Test func initWritesTheConfigFlowsAndGitignore() async throws {
    let root = try TestProjects.folder()
    let config = try ProjectConfig(
      id: "0D4C2B8E-6A1F-4E3D-9B7C-5A2E1F0D3C4B",
      targets: ProjectConfig.Targets(
        ios: ProjectConfig.IOSTarget(
          container: .project("App.xcodeproj"), scheme: "App", bundleID: "com.example.app")))
    let engine = try TestProjects.engine()

    let project = try await engine.initProject(at: root, config: config)

    #expect(project.config == config)
    let crampet = root.appending(path: ".crampet")
    #expect(
      try ProjectConfig(
        yaml: String(contentsOf: crampet.appending(path: "crampet.yaml"), encoding: .utf8))
        == config)
    #expect(
      try String(contentsOf: crampet.appending(path: ".gitignore"), encoding: .utf8)
        == "local/\nenv/*.env\n")
    #expect(try await engine.flows(project).isEmpty)
    #expect(try await engine.openProject(at: root) == project)

    let again = await #expect(throws: CrampetError.self) {
      try await engine.initProject(at: root, config: config)
    }
    #expect(again?.code == .invalidArguments)
  }

  @Test func initAddsToAnExistingGitignore() async throws {
    let root = try TestProjects.folder()
    let crampet = root.appending(path: ".crampet")
    try FileManager.default.createDirectory(at: crampet, withIntermediateDirectories: true)
    try Data("scratch/\n".utf8).write(to: crampet.appending(path: ".gitignore"))
    let config = try ProjectConfig(
      id: "0D4C2B8E-6A1F-4E3D-9B7C-5A2E1F0D3C4B",
      targets: ProjectConfig.Targets(
        ios: ProjectConfig.IOSTarget(
          container: .workspace("App.xcworkspace"), scheme: "App", bundleID: "com.example.app")))

    _ = try await TestProjects.engine().initProject(at: root, config: config)

    #expect(
      try String(contentsOf: crampet.appending(path: ".gitignore"), encoding: .utf8)
        == "scratch/\nenv/*.env\n")
  }

  @Test func flowsAreSummarisedInIDOrder() async throws {
    let root = try TestProjects.project(flows: [
      "auth/sign-in.flow.yaml": Self.signIn, "settings.flow.yaml": Self.settings,
    ])
    let engine = try TestProjects.engine()
    let project = try await engine.openProject(at: root)

    let flows = try await engine.flows(project)

    #expect(
      flows == [
        FlowSummary(
          id: "account.settings", name: "Open settings", intent: "Open the settings from Home",
          tags: [], environments: ["staging"], path: "settings.flow.yaml"),
        FlowSummary(
          id: "auth.sign-in", name: "Sign in", intent: "Sign in and land on Home",
          tags: ["auth", "smoke"], environments: [], path: "auth/sign-in.flow.yaml"),
      ])
    let flow = try await engine.flow("auth.sign-in", in: project)
    #expect(flow.yaml == Self.signIn)
    let unknown = await #expect(throws: CrampetError.self) {
      try await engine.flow("auth.sign-out", in: project)
    }
    #expect(unknown?.code == .invalidArguments)
  }

  @Test func flowsThatDontReadAreAnError() async throws {
    let root = try TestProjects.project(flows: ["broken.flow.yaml": "crampet: 0\nid: broken\n"])
    let engine = try TestProjects.engine()
    let project = try await engine.openProject(at: root)

    let error = await #expect(throws: CrampetError.self) { try await engine.flows(project) }

    #expect(error?.code == .flowInvalid)
  }

  @Test func inspectingTellsTheKind() async throws {
    let root = try TestProjects.folder()
    try Data(#"{ "dependencies": { "react-native": "0.80.0" } }"#.utf8)
      .write(to: root.appending(path: "package.json"))

    let descriptor = try await TestProjects.engine().inspect(at: root)

    #expect(descriptor.kind == .reactNative)
    #expect(!descriptor.supported)
  }

  @Test func theConfigurationPrintsWithoutTheEnvironment() throws {
    let configuration = EngineConfiguration(
      store: URL(filePath: "/tmp/store"), environment: ["SECRET_PIN": "4321"])

    var dumped = ""
    dump(configuration, to: &dumped)

    #expect(!dumped.contains("4321"))
    #expect(!"\(configuration)".contains("4321"))
    #expect(!"\(Engine(configuration: configuration))".contains("4321"))
  }
}
