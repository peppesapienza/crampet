import CrampetEngine
import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Foundation

/// One file of a session's evidence, with what its D30 name says: the flow and step it shows.
public struct EvidenceItem: Identifiable, Hashable, Sendable {
  public enum Kind: Hashable, Sendable, CaseIterable {
    case snapshot, screenshot, log, crashReport, other
  }

  /// Under `artifacts/`.
  public let path: String
  public let bytes: Int
  public let url: URL
  public let kind: Kind
  /// `nil` for the session's own files, such as `driver.log`.
  public let flowID: FlowID?
  /// 1 for a flow's first run, and for the session's own files; a retry's folder says which.
  public let attempt: Int
  /// The step it shows: its own, or the step its flow stopped at.
  public let step: StepPath?
  /// The screen where its flow stopped (`divergence.*`, `crash.ips`).
  public let isDivergence: Bool
  /// Its step's intent, as the run logged it.
  public let intent: String?

  public var id: String { path }
  /// The file's name, without its folder.
  public var name: String { String(path.split(separator: "/").last ?? "") }
  /// The flow folder it's in: the flow's id, `@<attempt>` for a retry; `""` for the session's own.
  public var folder: String {
    flowID == nil ? "" : String(path.split(separator: "/")[0])
  }

  /// - Parameters:
  ///   - run: names the step a flow stopped at, and each step's intent.
  ///   - latestAttempts: each flow's last run, the one its result's `stoppedAt` is of.
  init(_ file: SessionEvidence.File, in run: RunViewState, latestAttempts: [FlowID: Int]) {
    path = file.path
    bytes = file.bytes
    url = file.url
    if let name = EvidenceFile.Name(path: file.path) {
      kind =
        switch name.format {
        case .snapshot: .snapshot
        case .screenshot: .screenshot
        case .crashReport: .crashReport
        }
      flowID = name.flowID
      attempt = name.attempt
      isDivergence = name.kind != .step
      // An earlier attempt's stop isn't the result's: the log only has the last one's.
      let isLatest = name.attempt == latestAttempts[name.flowID, default: 1]
      let step =
        name.step
        ?? (isLatest ? run.flows.first { $0.id == name.flowID }?.result?.stoppedAt : nil)
      self.step = step
      intent = step.flatMap { run.intent(at: $0, of: name.flowID) }
    } else {
      kind = file.path.hasSuffix(".log") ? .log : .other
      flowID = nil
      attempt = 1
      isDivergence = false
      step = nil
      intent = nil
    }
  }
}

/// A flow run's files, or the session's own, as the Evidence tab lists them.
public struct EvidenceGroup: Identifiable, Hashable, Sendable {
  /// The flow folder; `""` for the session's own files.
  public let id: String
  public let flowID: FlowID?
  /// `nil` for the session's files, and a flow that hasn't finished.
  public let status: RunResult.Status?
  public let items: [EvidenceItem]

  public var bytes: Int { items.map(\.bytes).reduce(0, +) }
}

extension [SessionEvidence.File] {
  /// The files as the Evidence tab shows them, each named by `run`.
  func items(in run: RunViewState) -> [EvidenceItem] {
    let names = map { EvidenceFile.Name(path: $0.path) }
    let latest = Dictionary(
      names.compactMap { $0.map { ($0.flowID, $0.attempt) } }, uniquingKeysWith: Swift.max)
    return map { EvidenceItem($0, in: run, latestAttempts: latest) }
  }
}

extension [EvidenceItem] {
  /// The session's own files first, then each flow's in the run's order, a flow the log doesn't
  /// name (a copied folder) after them by name.
  func grouped(in run: RunViewState) -> [EvidenceGroup] {
    let order = Dictionary(
      run.flows.enumerated().map { ($1.id, $0) }, uniquingKeysWith: { first, _ in first })
    let byFolder = Dictionary(grouping: self, by: \.folder)
    let folders = byFolder.keys.sorted { lhs, rhs in
      let left = byFolder[lhs]?.first?.flowID.flatMap { order[$0] } ?? Int.max
      let right = byFolder[rhs]?.first?.flowID.flatMap { order[$0] } ?? Int.max
      if lhs.isEmpty != rhs.isEmpty { return lhs.isEmpty }
      return (left, lhs) < (right, rhs)
    }
    return folders.map { folder in
      let items = byFolder[folder] ?? []
      let flowID = items.first?.flowID
      let status = flowID.flatMap { id in run.flows.first { $0.id == id }?.result?.status }
      return EvidenceGroup(id: folder, flowID: flowID, status: status, items: items)
    }
  }
}

extension RunViewState {
  /// The intent of the step at `path` of `flow`'s run, as the log gives it.
  public func intent(at path: StepPath, of flow: FlowID) -> String? {
    progress.flows.first { $0.id == flow }?.intent(at: path)
  }
}
