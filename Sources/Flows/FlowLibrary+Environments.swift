import CrampetPrimitives

// A flow's `env` restricts the environments it runs in (D41): empty means any, and a run without
// an environment runs only the flows that name none. The restriction is transitive: a flow
// can't run where a flow it calls can't.

extension Flow {
  /// Whether its own `env` lets it run in `environment` (`nil`: the run has none). The flows it
  /// calls may still not (`FlowLibrary.restriction(of:in:)`).
  public func runs(in environment: String?) -> Bool {
    environments.isEmpty || environment.map(environments.contains) == true
  }
}

extension FlowLibrary {
  /// Why a flow can't run in an environment: its own `env`, or that of a flow it calls.
  public struct Restriction: Sendable, Hashable, CustomStringConvertible {
    /// The flow that can't run.
    public let flow: FlowID
    /// The flow whose `env` leaves the environment out: `flow` itself, or one it calls (directly
    /// or not).
    public let restrictedBy: FlowID
    /// `restrictedBy`'s `env`.
    public let environments: [String]

    /// `it runs only in staging`, `it calls auth.login, which runs only in staging`.
    public var description: String {
      let only = "runs only in \(environments.map { "`\($0)`" }.listed)"
      return restrictedBy == flow ? "it \(only)" : "it calls `\(restrictedBy)`, which \(only)"
    }
  }

  /// The flows a run picks and those it leaves out for their environment (D41).
  public struct Selection: Sendable, Hashable {
    /// The flows to run, in id order.
    public let flows: [Flow]
    /// The flows picked by tag, or as every flow, that can't run in the run's environment, in id
    /// order: reported as skipped, not failed.
    public let skipped: [Restriction]
  }

  /// The flows `crampet run --flow … --tag … --env …` runs: those whose id is one of `ids` or that
  /// have one of `tags`, every flow when both are empty; without those that can't run in
  /// `environment` (`restriction(of:in:)`), which are skipped.
  ///
  /// - Parameter environment: The run's, from `--env`; `nil` when it has none.
  /// - Throws: `INVALID_ARGS` for an id or a tag no flow has (a typo would run fewer flows than
  ///   meant), or a flow named by id that can't run in `environment`: it was asked for.
  public func selecting(
    ids: [FlowID] = [], tags: [String] = [], environment: String?
  ) throws -> Selection {
    let picked = try picking(ids: ids, tags: tags)
    let explicit = Set(ids)
    var flows: [Flow] = []
    var skipped: [Restriction] = []
    for flow in picked {
      guard let restriction = restriction(of: flow, in: environment) else {
        flows.append(flow)
        continue
      }
      guard !explicit.contains(flow.id) else {
        let place = environment.map { "in `\($0)`" } ?? "without an environment"
        throw CrampetError(
          code: .invalidArguments, message: "`\(flow.id)` can't run \(place): \(restriction)",
          hint: environment == nil ? "Pass --env with one of the environments it runs in" : nil)
      }
      skipped.append(restriction)
    }
    return Selection(flows: flows, skipped: skipped)
  }

  /// Why `flow` can't run in `environment`: the first flow, `flow` itself or one it calls (in
  /// step order, depth first), whose `env` leaves `environment` out. `nil` when it can run.
  ///
  /// - Parameter environment: `nil` for a run without one.
  public func restriction(of flow: Flow, in environment: String?) -> Restriction? {
    var visited = Set<FlowID>()
    func restricting(_ flow: Flow) -> Flow? {
      guard visited.insert(flow.id).inserted else { return nil }
      if !flow.runs(in: environment) { return flow }
      for step in flow.steps {
        guard case .runFlow(let call) = step.action, let called = try? self.flow(call.ref) else {
          continue
        }
        if let restricting = restricting(called) { return restricting }
      }
      return nil
    }
    return restricting(flow).map {
      Restriction(flow: flow.id, restrictedBy: $0.id, environments: $0.environments)
    }
  }
}

extension [String] {
  /// `a`, `a and b`, `a, b and c`.
  fileprivate var listed: String {
    guard let last, count > 1 else { return first ?? "" }
    return dropLast().joined(separator: ", ") + " and " + last
  }
}
