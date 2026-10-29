import CrampetDevice
import CrampetEngine
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation
import Observation

/// A session's evidence as its Evidence tab shows it: the files grouped by flow, where each flow
/// that didn't pass stopped, and a preview of the chosen file (D26, D30). The run's view state
/// names the flows and steps, so each call that needs them takes it.
@MainActor @Observable
public final class EvidenceModel {
  public enum Phase: Sendable {
    case loading
    case loaded
    case failed(CrampetError)
  }

  /// The chosen file, read for the inspector.
  public enum Preview: Hashable, Sendable {
    case snapshot(SnapshotPreview)
    /// A PNG's data.
    case screenshot(Data)
    /// The file's last lines, for a log.
    case log([String])
    /// Nothing to draw: Quick Look shows it.
    case file
    case failed(String)
  }

  /// Where a flow that didn't pass stopped.
  public struct Stop: Hashable, Sendable {
    public let flowID: FlowID
    public let step: StepPath?
    public let error: CrampetError?
    /// The step as its flow file writes it.
    public let definition: StepRow?
    public let screenshot: EvidenceItem?
    public let snapshot: EvidenceItem?
    /// `snapshot`, read, with the nearest elements marked: the inspector and Compare reuse it.
    fileprivate(set) var preview: SnapshotPreview?
    /// What the screen held nearest to what the step looked for, closest first.
    public fileprivate(set) var nearest: [Candidate] = []
    /// The same step in the last run that passed the flow, when it has one.
    public fileprivate(set) var lastGreen: LastGreenEvidence?

    /// Whether `compare` has both screens to show.
    public var canCompare: Bool { lastGreen != nil && step != nil && preview != nil }
  }

  public struct Candidate: Hashable, Sendable {
    /// `button "Delete card"`.
    public let title: String
    public let likenesses: [SelectorMatcher.Likeness]
  }

  /// A failing step's screen beside the same step's in the last green run.
  public struct Comparison: Hashable, Sendable, Identifiable {
    public let flowID: FlowID
    public let step: StepPath
    public let green: SnapshotPreview
    public let failing: SnapshotPreview
    public let lastGreen: LastGreenEvidence

    public var changes: (removed: [SnapshotPreview.Element], added: [SnapshotPreview.Element]) {
      failing.changes(since: green)
    }

    public var id: String { "\(flowID)/\(step)" }
  }

  public let session: SessionID
  public private(set) var phase = Phase.loading
  public private(set) var items: [EvidenceItem] = []
  public private(set) var stops: [Stop] = []
  /// Only files of this kind; all when `nil`.
  public var kind: EvidenceItem.Kind?
  /// Narrows the files to those whose flow, step, intent or name contain it.
  public var query = ""
  public var selection: EvidenceItem.ID?
  public private(set) var preview: Preview?
  public var comparison: Comparison?
  /// Why the last `compare` couldn't show the two screens.
  public var comparisonFailure: String?
  /// The file Quick Look shows, from the tab or the inspector; `nil` when it's closed.
  public var quickLook: URL?

  /// Groups folded or unfolded by hand; the others fold when their flow passed.
  private var folding: [EvidenceGroup.ID: Bool] = [:]
  @ObservationIgnored private let reader: any EvidenceReading

  /// How much of a log the inspector shows.
  static let logLines = 200

  public init(session: SessionID, reader: some EvidenceReading) {
    self.session = session
    self.reader = reader
  }

  /// Reads the session's files again, then where its flows stopped. Its flows' files appear as
  /// they finish, so the tab calls this whenever another one has.
  public func load(in run: RunViewState) async {
    do {
      let files = try await reader.evidence(of: session).files
      // A newer load started when another flow finished: this one's view is older.
      try Task.checkCancellation()
      items = files.items(in: run)
      phase = .loaded
      if selection == nil { selection = stopsFirst(in: run)?.id }
      let stopped = Set(stops.map(\.flowID))
      try await loadStops(in: run)
      // A flow that fails while the tab is open is what a reader looks at next, unless they're
      // already on where one stopped.
      if selected?.isDivergence != true,
        let new = stops.first(where: { !stopped.contains($0.flowID) }),
        let item = new.screenshot ?? new.snapshot
      {
        reveal(item)
      }
    } catch is CancellationError {
    } catch {
      phase = .failed(CrampetError(wrapping: error))
    }
  }

  public var count: Int { items.count }
  public var bytes: Int { items.map(\.bytes).reduce(0, +) }

  public func count(of kind: EvidenceItem.Kind) -> Int { items.count { $0.kind == kind } }

  /// The files the filters let through, grouped: the session's own, then each flow's in run order.
  public func groups(in run: RunViewState) -> [EvidenceGroup] {
    let needle = query.trimmingCharacters(in: .whitespaces).lowercased()
    let shown = items.filter { item in
      guard kind == nil || item.kind == kind else { return false }
      guard !needle.isEmpty else { return true }
      let words = [
        item.path, item.flowID.flatMap { run.name(of: $0) }, item.step?.rawValue, item.intent,
      ]
      return words.contains { $0?.lowercased().contains(needle) == true }
    }
    return shown.grouped(in: run)
  }

  public func isFolded(_ group: EvidenceGroup) -> Bool {
    folding[group.id] ?? (group.status == .passed)
  }

  public func toggle(_ group: EvidenceGroup) {
    folding[group.id] = !isFolded(group)
  }

  /// Moves the selection to the next shown file (`offset` 1) or the previous one (-1).
  public func moveSelection(by offset: Int, in run: RunViewState) {
    let shown = groups(in: run).filter { !isFolded($0) }.flatMap(\.items)
    guard !shown.isEmpty else { return }
    let index = shown.firstIndex { $0.id == selection }.map { $0 + offset } ?? 0
    selection = shown[min(max(index, 0), shown.count - 1)].id
  }

  /// Chooses a file and unfolds its group, as a click on "Where it stopped" does.
  public func reveal(_ item: EvidenceItem) {
    folding[item.folder] = false
    selection = item.id
  }

  public var selected: EvidenceItem? { items.first { $0.id == selection } }

  /// Opens Quick Look on the chosen file, or closes it, as Space does in Finder.
  public func toggleQuickLook() {
    quickLook = quickLook == nil ? selected?.url : nil
  }

  /// Reads the chosen file for the inspector.
  public func loadPreview(in run: RunViewState) async {
    guard let item = selected else {
      preview = nil
      return
    }
    let step = item.step.flatMap { step in item.flowID.flatMap { run.step(at: step, of: $0) } }
    let read: Preview
    do {
      switch item.kind {
      case .snapshot:
        if let stopped = stops.first(where: { $0.snapshot?.id == item.id })?.preview {
          read = .snapshot(stopped)
        } else {
          let snapshot = try await reader.snapshot(at: item.url)
          read =
            if item.isDivergence {
              .snapshot(SnapshotPreview(snapshot, nearest: step.nearest(in: snapshot)))
            } else {
              .snapshot(SnapshotPreview(snapshot, step: step))
            }
        }
      case .screenshot: read = .screenshot(try await Self.contents(of: item.url))
      case .log: read = .log(try await Self.tail(of: item.url, lines: Self.logLines))
      case .crashReport, .other: read = .file
      }
    } catch is CancellationError {
      return
    } catch {
      read = .failed(CrampetError(wrapping: error).message)
    }
    guard selection == item.id else { return }
    preview = read
  }

  /// The chosen stop's screen beside the same step's in its last green run.
  public func compare(_ stop: Stop, in run: RunViewState) async {
    guard let lastGreen = stop.lastGreen, let step = stop.step, let failing = stop.preview
    else { return }
    do {
      let green = SnapshotPreview(
        try await reader.snapshot(at: lastGreen.snapshot.url),
        step: run.step(at: step, of: stop.flowID))
      comparison = Comparison(
        flowID: stop.flowID, step: step, green: green, failing: failing, lastGreen: lastGreen)
    } catch is CancellationError {
    } catch {
      comparisonFailure = CrampetError(wrapping: error).message
    }
  }

  /// The first file where a flow stopped, else the first file.
  private func stopsFirst(in run: RunViewState) -> EvidenceItem? {
    let ordered = items.grouped(in: run).flatMap(\.items)
    return ordered.first { $0.isDivergence && $0.kind == .screenshot }
      ?? ordered.first(where: \.isDivergence) ?? ordered.first
  }

  private func loadStops(in run: RunViewState) async throws {
    var found: [Stop] = []
    for flow in run.flows {
      guard let result = flow.result, result.status != .passed else { continue }
      let divergences = items.filter { $0.flowID == flow.id && $0.isDivergence }
      let latest = divergences.map(\.attempt).max()
      let own = divergences.filter { $0.attempt == latest }
      let step = result.stoppedAt.flatMap { run.step(at: $0, of: flow.id) }
      var stop = Stop(
        flowID: flow.id, step: result.stoppedAt, error: result.error,
        definition: step.map(StepRow.init), screenshot: own.first { $0.kind == .screenshot },
        snapshot: own.first { $0.kind == .snapshot })
      if let file = stop.snapshot, let snapshot = try? await reader.snapshot(at: file.url) {
        let nearest = step.nearest(in: snapshot)
        stop.preview = SnapshotPreview(snapshot, nearest: nearest)
        stop.nearest = nearest.map { Candidate(title: $0.node.title, likenesses: $0.likenesses) }
      }
      if let path = result.stoppedAt {
        // A session the index doesn't know (a copied folder) has no history to compare with.
        stop.lastGreen = try? await reader.lastGreenEvidence(
          of: flow.id, at: path, comparedWith: session)
      }
      found.append(stop)
    }
    try Task.checkCancellation()
    stops = found
  }

  @concurrent private static func contents(of url: URL) async throws -> Data {
    try Data(contentsOf: url)
  }

  /// The last `lines` lines of the file at `url`, read from its end: a run's log is hundreds of KB.
  @concurrent static func tail(of url: URL, lines: Int) async throws -> [String] {
    let handle = try FileHandle(forReadingFrom: url)
    defer { try? handle.close() }
    let size = try handle.seekToEnd()
    // A driver log line is well under 512 bytes.
    let window = UInt64(lines * 512)
    try handle.seek(toOffset: size > window ? size - window : 0)
    let text = String(decoding: try handle.readToEnd() ?? Data(), as: UTF8.self)
    var all = text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
    if size > window, !all.isEmpty { all.removeFirst() }
    if all.last == "" { all.removeLast() }
    return Array(all.suffix(lines))
  }
}

extension Optional where Wrapped == Step {
  /// What the screen held nearest to what the step looked for.
  fileprivate func nearest(in snapshot: Snapshot) -> [SelectorMatcher.Candidate] {
    guard let selector = self?.lookedFor else { return [] }
    return SelectorMatcher.withoutVariables.nearest(to: selector, in: snapshot)
  }
}
