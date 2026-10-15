import CrampetFlows
import CrampetPrimitives

extension Variables {
  /// Checks, before a run starts, that every `${vars.NAME}` the flows use has a value: one of
  /// `values` (the environment file's and `--var`'s), or in a called flow one its `runFlow` step
  /// passes. A run then never stops halfway, or after minutes of other flows, for a variable
  /// nobody set.
  ///
  /// Secrets aren't checked: they're fetched only when a step types one (boundary 7).
  ///
  /// - Parameters:
  ///   - flows: The flows the run runs; the flows they call are checked too.
  ///   - library: Where `runFlow` finds the flows it calls.
  /// - Throws: `INVALID_ARGS` naming every variable without a value, and the flows and steps that
  ///   use it.
  public func check(_ flows: [Flow], in library: FlowLibrary) throws {
    var missing: [String: [String]] = [:]
    var visited = Set<Visit>()
    func visit(_ flow: Flow, names: Set<String>) {
      guard visited.insert(Visit(flow: flow.id, names: names)).inserted else { return }
      let uses =
        [("preconditions", flow.preconditions.templates)]
        + flow.steps.map { ("step \($0.id)", $0.action.templates) }
      for (place, templates) in uses {
        for template in templates {
          for case .variable(.value(let name)) in template.parts where !names.contains(name) {
            let use = "`\(flow.id)` \(place)"
            if missing[name]?.contains(use) != true { missing[name, default: []].append(use) }
          }
        }
      }
      for step in flow.steps {
        guard case .runFlow(let call) = step.action, let called = try? library.flow(call.ref)
        else { continue }
        visit(called, names: names.union(call.vars.keys))
      }
    }
    for flow in flows { visit(flow, names: Set(values.keys)) }
    guard !missing.isEmpty else { return }
    let unset = missing.sorted { $0.key < $1.key }.map { name, uses in
      "${vars.\(name)} (\(uses.joined(separator: ", ")))"
    }
    let (noun, pronoun) = unset.count == 1 ? ("value", "it") : ("values", "them")
    throw CrampetError(
      code: .invalidArguments, message: "No \(noun) for \(unset.joined(separator: ", "))",
      hint: """
        Declare \(pronoun) under the environment's `vars:` in crampet.yaml and set \(pronoun) in \
        .crampet/env/<name>.env or the env var NAME, or pass --var NAME=…
        """)
  }

  /// A flow checked with these names set; again with other names, a called flow may differ.
  private struct Visit: Hashable {
    let flow: FlowID
    let names: Set<String>
  }
}
