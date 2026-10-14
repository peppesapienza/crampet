import CrampetPrimitives
import CrampetYAML

extension Flow {
  /// Reads a flow file, strictly (D17): unknown keys and actions, values of the wrong kind and
  /// broken invariants are errors, located by file, line, column and step id.
  ///
  /// - Parameter source: The file's path, for error messages.
  /// - Throws: `FLOW_INVALID`.
  public init(yaml: String, source: String? = nil) throws {
    self = try FlowFormat.file.decode(Flow.self, from: yaml, source: source)
  }

  /// `init(yaml:source:)`, also returning the file, to locate problems found later
  /// (`unresolvedCalls`).
  static func read(yaml: String, source: String?) throws -> (flow: Flow, document: YAMLDocument) {
    let (flow, document) = try FlowFormat.file.read(Flow.self, from: yaml, source: source)
    return (flow, document)
  }

  /// A `FLOW_INVALID` for each `runFlow` step calling an id that `exists` rejects, located in
  /// `document` (from `read(yaml:source:)`) as a reading error is.
  func unresolvedCalls(in document: YAMLDocument, exists: (FlowID) -> Bool) -> [CrampetError] {
    steps.enumerated().compactMap { index, step in
      guard case .runFlow(let call) = step.action, !exists(call.ref) else { return nil }
      let path: [any CodingKey] = [
        CodingKeys.steps, IndexKey(index), Step.Action.Kind.runFlow, Step.RunFlow.CodingKeys.ref,
      ]
      return document.error(at: path, "`runFlow` calls `\(call.ref)`, and no flow has that id")
    }
  }
}
