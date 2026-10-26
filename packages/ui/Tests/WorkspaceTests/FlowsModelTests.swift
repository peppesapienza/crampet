import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetWorkspace

@MainActor
struct FlowsModelTests {
  @Test func rowsShowTagsStepsAndTheWorstGrade() async throws {
    let model = try FlowsModel(project: .fake, catalog: FakeCatalog())

    await model.load()

    #expect(model.rows.map(\.id) == ["account.settings", "auth.sign-in"])
    let signIn = try #require(model.row("auth.sign-in"))
    #expect(signIn.stepCount == 3)
    #expect(signIn.flow.tags == ["auth", "smoke"])
    // `{ id }` is A, a role and label B, and a label alone C.
    #expect(signIn.worstGrade == .c)
    #expect(model.row("account.settings")?.worstGrade == nil)
    #expect(model.flowCount(weakestGrade: .c) == 1)
    #expect(model.flowCount(weakestGrade: .a) == 0)
    #expect(signIn.lastResult == nil)
  }

  @Test func filtersByTagAndSearch() async throws {
    let model = try FlowsModel(project: .fake, catalog: FakeCatalog())
    await model.load()
    #expect(model.tags == ["auth", "smoke"])

    model.selectedTag = "smoke"
    #expect(model.visibleRows.map(\.id) == ["auth.sign-in"])

    model.selectedTag = nil
    model.searchText = "settings"
    #expect(model.visibleRows.map(\.id) == ["account.settings"])
    model.searchText = "  sign   home "
    #expect(model.visibleRows.map(\.id) == ["auth.sign-in"])
    model.searchText = "nothing like this"
    #expect(model.visibleRows.isEmpty)
  }

  @Test func rowsCarryTheLastResult() async throws {
    let catalog = FakeCatalog()
    await catalog.setResult(.stub("auth.sign-in", .failed))
    let model = try FlowsModel(project: .fake, catalog: catalog)

    await model.load()

    #expect(model.row("auth.sign-in")?.lastResult?.status == .failed)
    #expect(model.row("account.settings")?.lastResult == nil)
  }

  @Test func flowsThatDontReadAreAFailure() async throws {
    let catalog = FakeCatalog()
    await catalog.fail(with: CrampetError(code: .flowInvalid, message: "a.flow.yaml: no steps"))
    let model = try FlowsModel(project: .fake, catalog: catalog)

    await model.load()

    guard case .failed(let error) = model.phase else {
      Issue.record("Expected a failure, got \(model.phase)")
      return
    }
    #expect(error.code == .flowInvalid)
  }

  @Test func resultsThatCantBeReadDontHideTheFlows() async throws {
    let catalog = FakeCatalog()
    await catalog.failResults()
    let model = try FlowsModel(project: .fake, catalog: catalog)

    await model.load()

    guard case .loaded = model.phase else {
      Issue.record("Expected the flows, got \(model.phase)")
      return
    }
    #expect(model.rows.count == 2)
  }

  @Test func savingEditsTheFlowAndReloadsTheTable() async throws {
    let model = try FlowsModel(project: .fake, catalog: FakeCatalog())
    await model.load()
    let editor = try #require(model.editor(for: "auth.sign-in"))
    #expect(!editor.isDirty)

    editor.text = editor.text.replacing("tags: [auth, smoke]", with: "tags: [auth]")
    #expect(editor.isDirty)
    await editor.check()
    #expect(editor.problem == nil)
    await editor.save()

    #expect(!editor.isDirty)
    #expect(model.row("auth.sign-in")?.flow.tags == ["auth"])
    #expect(model.editor(for: "auth.sign-in") === editor)
  }

  @Test func textThatDoesntReadCantBeSaved() async throws {
    let model = try FlowsModel(project: .fake, catalog: FakeCatalog())
    await model.load()
    let editor = try #require(model.editor(for: "auth.sign-in"))

    editor.text = editor.text.replacing("tapOn:", with: "tapOnn:")
    await editor.check()

    #expect(editor.problem?.code == .flowInvalid)
    #expect(!editor.canSave)
    await editor.save()
    #expect(model.row("auth.sign-in")?.flow.steps.count == 3)

    editor.revert()
    #expect(editor.problem == nil)
    #expect(!editor.isDirty)
  }

  @Test func theFlowsIdCantBeEdited() async throws {
    let model = try FlowsModel(project: .fake, catalog: FakeCatalog())
    await model.load()
    let editor = try #require(model.editor(for: "auth.sign-in"))

    editor.text = editor.text.replacing("id: auth.sign-in", with: "id: auth.other")
    await editor.check()

    #expect(editor.problem?.code == .flowInvalid)
  }

  @Test func aDraftSurvivesAReloadThatChangesTheFile() async throws {
    let catalog = FakeCatalog()
    let model = try FlowsModel(project: .fake, catalog: catalog)
    await model.load()
    let editor = try #require(model.editor(for: "auth.sign-in"))
    editor.text += "# draft\n"
    await catalog.replace(FakeCatalog.signIn.replacing("[auth, smoke]", with: "[smoke]"))

    await model.load()

    #expect(editor.text.hasSuffix("# draft\n"))
    #expect(editor.savedText.contains("tags: [smoke]"))
    #expect(editor.isDirty)
  }

  @Test func stepRowsShowActionSelectorAndGrade() async throws {
    let model = try FlowsModel(project: .fake, catalog: FakeCatalog())
    await model.load()

    let steps = try #require(model.row("auth.sign-in")).steps

    #expect(steps.map(\.action) == ["tapOn", "inputText", "assertVisible"])
    #expect(steps[0].selector == #"{ id: "welcome.signIn" }"#)
    #expect(steps[0].fallbacks == [#"{ role: button, label: "Sign in" }"#])
    #expect(steps[0].grade == .a)
    #expect(steps[1].detail == #""${secrets.PASSWORD}""#)
    #expect(steps[1].grade == .c)
    #expect(steps[2].isLocked)
  }
}

extension Project {
  static var fake: Project {
    get throws {
      try Project(
        root: URL(filePath: "/work/app"),
        config: ProjectConfig(
          id: "3F2504E0-4F89-41D3-9A0C-0305E82C3301",
          targets: .init(
            ios: .init(
              container: .project("App.xcodeproj"), scheme: "App", bundleID: "com.example.app"))))
    }
  }
}

/// A project's flows held in memory, read and checked as the Engine does.
actor FakeCatalog: FlowCatalog {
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
          fallbacks: [{ role: button, label: "Sign in" }]
      - id: s2
        intent: Enter the password
        inputText:
          selector: { label: "Password" }
          text: "${secrets.PASSWORD}"
      - id: s3
        intent: Home shows
        assertVisible:
          selector: { id: "home.title" }
        locked: true

    """
  static let settings = """
    crampet: 0
    id: account.settings
    name: Open settings
    intent: Open the settings from Home
    steps:
      - id: s1
        intent: Sign in
        runFlow:
          ref: auth.sign-in

    """

  private var texts: [FlowID: String] = ["auth.sign-in": signIn, "account.settings": settings]
  private var results: [FlowID: RecordedResult] = [:]
  private var failure: CrampetError?
  private var resultsFail = false

  func setResult(_ result: RecordedResult) { results[result.flowID] = result }
  func fail(with error: CrampetError) { failure = error }
  func failResults() { resultsFail = true }
  func replace(_ text: String) { texts["auth.sign-in"] = text }

  func allFlows(_ project: Project) throws -> [Flow] {
    if let failure { throw failure }
    return try texts.values.map { try Flow(yaml: $0) }.sorted { $0.id < $1.id }
  }

  nonisolated func flowsFolder(of project: Project) -> URL {
    project.root.appending(path: ".crampet/flows")
  }

  func lastResults(of project: Project) throws -> [FlowID: RecordedResult] {
    if resultsFail { throw CrampetError(code: .storageFailed, message: "No index") }
    return results
  }

  func checkFlow(yaml: String, replacing id: FlowID?, in project: Project) throws -> Flow {
    let flow = try Flow(yaml: yaml)
    if let id, flow.id != id {
      throw CrampetError(code: .flowInvalid, message: "The id can't change")
    }
    return flow
  }

  func saveFlow(yaml: String, replacing id: FlowID?, in project: Project) throws -> Flow {
    let flow = try checkFlow(yaml: yaml, replacing: id, in: project)
    texts[flow.id] = flow.yaml
    return flow
  }
}

extension RecordedResult {
  static func stub(_ flow: FlowID, _ status: RunResult.Status) -> RecordedResult {
    RecordedResult(
      runID: RunID(), flowID: flow, version: FlowSnapshotID(rawValue: 1), calledVersions: [:],
      status: status, duration: .seconds(2), finishedAt: Date(timeIntervalSince1970: 1_791_900_000),
      stoppedAt: nil, error: nil, steps: [])
  }
}
