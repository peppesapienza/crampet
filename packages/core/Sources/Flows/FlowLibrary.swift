import CrampetPrimitives
import CrampetYAML

/// A project's flows, checked as a set: every flow file reads (D17), no two flows share an id, and
/// every `runFlow` calls a flow that's here. A run resolves `runFlow` through it, so the flows a
/// run calls are the ones it started with.
///
/// A flow's identity is its `id`, not its file: a file can be anywhere under `.crampet/flows/`, and
/// a new flow is saved at the path its id implies.
public struct FlowLibrary: Sendable {
  /// Every flow, in id order.
  public let flows: [Flow]
  /// Each flow, by its file's path under `.crampet/flows/`.
  private let files: [String: Flow]
  /// Each flow's path, by id.
  private let paths: [FlowID: String]

  /// Reads and checks a project's flow files, `texts` by their path under `.crampet/flows/`.
  ///
  /// - Throws: `FLOW_INVALID` naming every problem: a file that doesn't read, two flows with the same
  ///   id, a `runFlow` calling an id no flow has (with its file, line and step id).
  public init(files texts: [String: String]) throws {
    var problems: [CrampetError] = []
    var read: [String: (flow: Flow, document: YAMLDocument)] = [:]
    for (path, yaml) in texts {
      do {
        read[path] = try Flow.read(yaml: yaml, source: path)
      } catch let error as CrampetError {
        problems.append(error)
      }
    }
    for (id, holders) in Dictionary(grouping: read, by: \.value.flow.id) where holders.count > 1 {
      problems.append(
        .flowInvalid(
          "\(holders.map(\.key).sorted().joined(separator: ", ")) all have the id `\(id)`",
          hint: "A flow's id is its identity: give each flow its own"))
    }
    // A call to a flow that didn't read would be reported twice.
    if problems.isEmpty {
      let ids = Set(read.values.map(\.flow.id))
      for file in read.values {
        problems += file.flow.unresolvedCalls(in: file.document, exists: ids.contains)
      }
    }
    if let error = problems.combined { throw error }
    self.init(read.mapValues(\.flow))
  }

  /// - Parameter files: Flows that hold as a set, by path.
  private init(_ files: [String: Flow]) {
    self.files = files
    flows = files.values.sorted { $0.id < $1.id }
    paths = Dictionary(uniqueKeysWithValues: files.map { ($1.id, $0) })
  }

  /// The flow with this id, for `runFlow`.
  ///
  /// - Throws: `FLOW_INVALID` when there's none.
  public func flow(_ id: FlowID) throws -> Flow {
    guard let flow = paths[id].flatMap({ files[$0] }) else {
      throw CrampetError.flowInvalid("No flow has the id `\(id)`")
    }
    return flow
  }

  /// `flows` and every flow they call, at any depth, each once, in id order: the flows a run of
  /// `flows` can reach.
  public func reachable(from flows: [Flow]) -> [Flow] {
    var reached: [FlowID: Flow] = [:]
    var pending = flows
    while let flow = pending.popLast() {
      guard reached.updateValue(flow, forKey: flow.id) == nil else { continue }
      pending += flow.calls.compactMap { try? self.flow($0.ref) }
    }
    return reached.values.sorted { $0.id < $1.id }
  }

  /// What the set's checks warn about without refusing it: each flow's assertion coverage (O9).
  public struct Warning: Hashable, Sendable, CustomStringConvertible {
    public let flowID: FlowID
    /// The flow's file under `.crampet/flows/`.
    public let path: String
    public let coverage: Flow.CoverageWarning

    public var description: String { "\(path): \(coverage)" }
  }

  /// Every flow's warnings, in id order.
  public var warnings: [Warning] {
    flows.flatMap { flow in
      flow.coverageWarnings.map {
        Warning(flowID: flow.id, path: paths[flow.id] ?? flow.id.filePath, coverage: $0)
      }
    }
  }

  /// The path of the flow's file under `.crampet/flows/`.
  public func path(of id: FlowID) -> String? { paths[id] }

  public var summaries: [FlowSummary] {
    files.map { path, flow in
      FlowSummary(
        id: flow.id, name: flow.name, intent: flow.intent, tags: flow.tags,
        environments: flow.environments, path: path)
    }.sorted { $0.id < $1.id }
  }

  /// The flows `--flow … --tag …` pick, in id order: those whose id is one of `ids` or that have one
  /// of `tags`; every flow when both are empty.
  ///
  /// - Throws: `INVALID_ARGS` for an id or a tag no flow has.
  func picking(ids: [FlowID], tags: [String]) throws -> [Flow] {
    guard !ids.isEmpty || !tags.isEmpty else { return flows }
    if let missing = ids.first(where: { paths[$0] == nil }) {
      throw CrampetError(code: .invalidArguments, message: "No flow has the id `\(missing)`")
    }
    let known = Set(flows.flatMap(\.tags))
    if let missing = tags.first(where: { !known.contains($0) }) {
      throw CrampetError(code: .invalidArguments, message: "No flow has the tag `\(missing)`")
    }
    let (ids, tags) = (Set(ids), Set(tags))
    return flows.filter { ids.contains($0.id) || !tags.isDisjoint(with: $0.tags) }
  }

  /// The library with `flow` saved, and its file's path: that of the flow it replaces, or for a new
  /// flow the path its id implies (`FlowID.filePath`).
  ///
  /// - Throws: `FLOW_INVALID` when the set wouldn't hold: `flow` calls a flow that isn't here, or
  ///   the path its id implies already holds another flow.
  public func saving(_ flow: Flow) throws -> (library: FlowLibrary, path: String) {
    let path = paths[flow.id] ?? flow.id.filePath
    if let other = files[path], other.id != flow.id {
      throw CrampetError.flowInvalid(
        "Can't save `\(flow.id)` at \(path): the flow `\(other.id)` is there",
        hint: "Move or rename one of the flows")
    }
    // The other flows hold, and keep their ids: only `flow`'s calls can be unresolved.
    let document = try Flow.read(yaml: flow.yaml, source: path).document
    let unresolved = flow.unresolvedCalls(in: document) {
      $0 == flow.id || paths[$0] != nil
    }
    if let error = unresolved.combined { throw error }
    var files = self.files
    files[path] = flow
    return (FlowLibrary(files), path)
  }
}

extension FlowID {
  /// Where a new flow with this id is saved under `.crampet/flows/`: its segments as folders, the
  /// last one as the file name (`auth.login` → `auth/login.flow.yaml`).
  public var filePath: String {
    rawValue.split(separator: ".").joined(separator: "/") + Flow.fileExtension
  }
}

extension [CrampetError] {
  /// One error for all of them, in order of their messages (which start with the file).
  fileprivate var combined: CrampetError? {
    guard count > 1 else { return first }
    let lines = sorted { $0.message < $1.message }.map { error in
      "- " + error.message + (error.hint.map { " (hint: \($0))" } ?? "")
    }
    return .flowInvalid("\(count) problems with the flows:\n" + lines.joined(separator: "\n"))
  }
}
