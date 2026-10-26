import CrampetFlows
import CrampetPrimitives
import CrampetProjects
import Foundation
import Observation

/// The Flows screen's state: the checkout's flows with their last results, the table's filters and
/// the editor of each flow opened. Views bind to it and send it intents.
@MainActor @Observable
public final class FlowsModel {
  public enum Phase: Sendable {
    case loading
    case loaded
    /// The flows don't read as a set; the error names every problem.
    case failed(CrampetError)
  }

  public private(set) var phase = Phase.loading
  public private(set) var rows: [FlowRow] = []
  public var searchText = ""
  public var selectedTag: String?
  /// The flow the screen shows in full, as the stack's pushed destination.
  public var openedFlow: FlowID?

  @ObservationIgnored private let project: Project
  @ObservationIgnored private let catalog: any FlowCatalog
  /// Kept while the screen lives, so a draft survives going back to the table.
  @ObservationIgnored private var editors: [FlowID: FlowEditor] = [:]

  public init(project: Project, catalog: some FlowCatalog) {
    self.project = project
    self.catalog = catalog
  }

  /// Where the flow files are, to reveal in Finder.
  public var folder: URL { catalog.flowsFolder(of: project) }

  /// Every tag some flow has, sorted.
  public var tags: [String] { Set(rows.flatMap(\.flow.tags)).sorted() }

  /// The rows the search and the tag filter leave, in id order.
  public var visibleRows: [FlowRow] {
    rows.filter { row in
      (selectedTag.map(row.flow.tags.contains) ?? true) && row.matches(searchText)
    }
  }

  /// How many flows have `grade` as their weakest selector's, for the selector-debt summary.
  public func flowCount(weakestGrade grade: ElementSelector.Grade) -> Int {
    rows.count { $0.worstGrade == grade }
  }

  public func row(_ id: FlowID) -> FlowRow? { rows.first { $0.id == id } }

  /// Reads the flows and their last results afresh. The results are a nicety: without the run
  /// index the table shows the flows with none.
  public func load() async {
    do {
      let flows = try await catalog.allFlows(project)
      let results = (try? await catalog.lastResults(of: project)) ?? [:]
      rows = flows.map { FlowRow(flow: $0, lastResult: results[$0.id]) }
      for row in rows { editors[row.id]?.rebase(onto: row.flow) }
      if let openedFlow, row(openedFlow) == nil { self.openedFlow = nil }
      if let selectedTag, !tags.contains(selectedTag) { self.selectedTag = nil }
      phase = .loaded
    } catch is CancellationError {
      return
    } catch {
      phase = .failed(CrampetError(wrapping: error))
    }
  }

  /// Shows a flow just saved, without reading every file and result again.
  private func replaceRow(of flow: Flow) {
    guard let index = rows.firstIndex(where: { $0.id == flow.id }) else { return }
    rows[index] = FlowRow(flow: flow, lastResult: rows[index].lastResult)
  }

  /// The editor of the flow `id`, kept for as long as the screen lives.
  public func editor(for id: FlowID) -> FlowEditor? {
    if let editor = editors[id] { return editor }
    guard let row = row(id) else { return nil }
    let editor = FlowEditor(
      flow: row.flow, project: project, catalog: catalog,
      onSaved: { [weak self] flow in self?.replaceRow(of: flow) })
    editors[id] = editor
    return editor
  }
}
