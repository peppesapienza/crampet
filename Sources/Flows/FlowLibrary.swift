import CrampetPrimitives

/// A project's flows, checked as a set: every flow file reads (D17), no two flows share an id, and
/// every `runFlow` calls a flow that's here. A `FlowRepository` loads it; a run resolves `runFlow`
/// through it, so the flows a run calls are the ones it started with.
///
/// A flow's identity is its `id`, not its file (docs/04-flow-format.md): a file can be anywhere
/// under `.crampet/flows/`, and a new flow is saved at the path its id implies.
public struct FlowLibrary: Sendable {
  /// A flow and its file.
  private struct Entry: Sendable {
    /// Under `.crampet/flows/`.
    let path: String
    let flow: Flow
  }

  /// Every flow, in id order.
  public let flows: [Flow]
  private let entries: [FlowID: Entry]

  /// Reads and checks a project's flow files.
  ///
  /// - Parameter files: Each flow file's text, by its path under `.crampet/flows/`
  ///   (`auth/login.flow.yaml`), which errors name.
  /// - Throws: `FLOW_INVALID` naming every problem: a file that doesn't read, two flows with the
  ///   same id, a `runFlow` calling an id no flow has (with its file, line and step id).
  public init(files: [String: String]) throws {
    var problems: [CrampetError] = []
    var read: [String: Flow] = [:]
    for (path, yaml) in files {
      do {
        read[path] = try Flow(yaml: yaml, source: path)
      } catch let error as CrampetError {
        problems.append(error)
      }
    }
    try self.init(read, texts: files, problems: problems)
  }

  /// - Parameters:
  ///   - files: Each flow, by its path.
  ///   - texts: The files' texts, to locate problems by line; without one, by step id only.
  ///   - problems: The files that didn't read.
  private init(
    _ files: [String: Flow], texts: [String: String] = [:], problems: [CrampetError] = []
  ) throws {
    var problems = problems
    let byID = Dictionary(grouping: files) { $0.value.id }
    for (id, holders) in byID where holders.count > 1 {
      problems.append(
        .flowInvalid(
          "\(holders.map(\.key).sorted().joined(separator: ", ")) all have the id `\(id)`",
          hint: "A flow's id is its identity: give each flow its own"))
    }
    // A call to a flow that didn't read would be reported twice.
    if problems.isEmpty {
      for (path, flow) in files {
        for (index, step) in flow.steps.enumerated() {
          guard case .runFlow(let call) = step.action, byID[call.ref] == nil else { continue }
          let message = "`runFlow` calls `\(call.ref)`, and no flow has that id"
          let error =
            if let yaml = texts[path] {
              Flow.error(
                message,
                at: [
                  Flow.CodingKeys.steps, IndexKey(index), Step.Action.Kind.runFlow,
                  Step.RunFlow.CodingKeys.ref,
                ], in: yaml, source: path)
            } else {
              CrampetError.flowInvalid("\(path): step \(step.id): \(message)")
            }
          problems.append(error)
        }
      }
    }
    if let error = problems.combined { throw error }

    flows = files.values.sorted { $0.id < $1.id }
    entries = Dictionary(uniqueKeysWithValues: files.map { ($1.id, Entry(path: $0, flow: $1)) })
  }

  /// The flow with this id.
  public subscript(id: FlowID) -> Flow? { entries[id]?.flow }

  /// The flow with this id, for `runFlow`.
  ///
  /// - Throws: `FLOW_INVALID` when there's none.
  public func flow(_ id: FlowID) throws -> Flow {
    guard let flow = self[id] else {
      throw CrampetError.flowInvalid("No flow has the id `\(id)`")
    }
    return flow
  }

  /// The path of the flow's file under `.crampet/flows/`.
  public func path(of id: FlowID) -> String? { entries[id]?.path }

  /// The flows `crampet run --flow … --tag …` runs, in id order: those whose id is one of `ids`
  /// or that have one of `tags`; every flow when both are empty.
  ///
  /// - Throws: `INVALID_ARGS` for an id or a tag no flow has: a typo would run fewer flows than
  ///   meant.
  public func selecting(ids: [FlowID] = [], tags: [String] = []) throws -> [Flow] {
    guard !ids.isEmpty || !tags.isEmpty else { return flows }
    if let missing = ids.first(where: { entries[$0] == nil }) {
      throw CrampetError(code: .invalidArguments, message: "No flow has the id `\(missing)`")
    }
    let known = Set(flows.flatMap(\.tags))
    if let missing = tags.first(where: { !known.contains($0) }) {
      throw CrampetError(code: .invalidArguments, message: "No flow has the tag `\(missing)`")
    }
    let (ids, tags) = (Set(ids), Set(tags))
    return flows.filter { ids.contains($0.id) || !tags.isDisjoint(with: $0.tags) }
  }

  /// The library with `flow` saved, and the path of its file: the file of the flow it replaces
  /// (the one with its id), or for a new flow the path its id implies (`FlowID.filePath`).
  ///
  /// - Throws: `FLOW_INVALID` when the set wouldn't hold: `flow` calls a flow that isn't here, or
  ///   the path its id implies already holds another flow.
  public func saving(_ flow: Flow) throws -> (library: FlowLibrary, path: String) {
    let path = entries[flow.id]?.path ?? flow.id.filePath
    if let other = entries.values.first(where: { $0.path == path && $0.flow.id != flow.id }) {
      throw CrampetError.flowInvalid(
        "Can't save `\(flow.id)` at \(path): the flow `\(other.flow.id)` is there",
        hint: "Move or rename one of the flows")
    }
    var files = Dictionary(uniqueKeysWithValues: entries.values.map { ($0.path, $0.flow) })
    files[path] = flow
    return (try FlowLibrary(files), path)
  }
}

extension FlowID {
  /// Where a new flow with this id is saved under `.crampet/flows/`: its segments as folders, the
  /// last one as the file name (`auth.login` → `auth/login.flow.yaml`).
  public var filePath: String {
    rawValue.split(separator: ".").joined(separator: "/") + ".flow.yaml"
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
