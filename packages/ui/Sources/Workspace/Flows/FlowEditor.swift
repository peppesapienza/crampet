import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import Observation

/// One flow's file text under edit: checks it as it changes and saves it in canonical form. The
/// text is the flow file's, so what the YAML view edits is what the structured view shows.
@MainActor @Observable
public final class FlowEditor {
  public var text: String
  /// What the file holds, in canonical form.
  public private(set) var savedText: String
  /// Why `text` can't be saved, once checked.
  public private(set) var problem: CrampetError?
  public private(set) var isSaving = false

  public let flowID: FlowID
  @ObservationIgnored private let project: Project
  @ObservationIgnored private let catalog: any FlowCatalog
  @ObservationIgnored private let onSaved: @MainActor (Flow) -> Void

  /// How long typing pauses before `checkAfterEditing` asks.
  public static let typingPause = Duration.milliseconds(350)

  public init(
    flow: Flow, project: Project, catalog: some FlowCatalog,
    onSaved: @escaping @MainActor (Flow) -> Void = { _ in }
  ) {
    flowID = flow.id
    let yaml = flow.yaml
    text = yaml
    savedText = yaml
    self.project = project
    self.catalog = catalog
    self.onSaved = onSaved
  }

  public var isDirty: Bool { text != savedText }
  public var canSave: Bool { isDirty && problem == nil && !isSaving }

  /// A view calls this from `.task(id: text)`, so typing again cancels the wait.
  public func checkAfterEditing() async {
    do {
      try await Task.sleep(for: Self.typingPause)
    } catch {
      return
    }
    await check()
  }

  /// Reads the text and checks it against the project's other flows, keeping what it finds in
  /// `problem`. An answer to text that has changed since is dropped.
  public func check() async {
    let checked = text
    guard checked != savedText else {
      problem = nil
      return
    }
    do {
      _ = try await catalog.checkFlow(yaml: checked, replacing: flowID, in: project)
      if checked == text { problem = nil }
    } catch is CancellationError {
      return
    } catch {
      if checked == text { problem = CrampetError(wrapping: error) }
    }
  }

  /// Saves the text; the file then holds its canonical form, which the text becomes.
  public func save() async {
    guard canSave else { return }
    isSaving = true
    defer { isSaving = false }
    do {
      let flow = try await catalog.saveFlow(yaml: text, replacing: flowID, in: project)
      let yaml = flow.yaml
      savedText = yaml
      text = yaml
      problem = nil
      onSaved(flow)
    } catch is CancellationError {
      return
    } catch {
      problem = CrampetError(wrapping: error)
    }
  }

  public func revert() {
    text = savedText
    problem = nil
  }

  /// Follows the flow as the files hold it now (another editor saved it): a draft in progress
  /// stays, and becomes a change on top of the new text.
  func rebase(onto flow: Flow) {
    let reloaded = flow.yaml
    guard reloaded != savedText else { return }
    if !isDirty { text = reloaded }
    savedText = reloaded
  }
}
