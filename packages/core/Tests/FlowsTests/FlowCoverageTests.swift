import Testing

@testable import CrampetFlows

/// The assertion-coverage lint (O9): what it warns about, and what it lets be.
struct FlowCoverageTests {
  @Test func aFlowThatChecksEachStageHasNoWarnings() throws {
    let flow = try Self.flow(["tap", "type", "type", "tap", "assert", "tap", "wait", "assert"])
    #expect(flow.coverageWarnings.isEmpty)
  }

  @Test func warnsWhenNothingIsAssertedAfterTheLastAction() throws {
    let flow = try Self.flow(["tap", "assert", "tap", "scroll", "wait"])
    #expect(flow.coverageWarnings == [.nothingAssertedAfter("s3")])
    #expect(
      "\(flow.coverageWarnings[0])"
        == "Nothing is asserted after `s3`, the last action: the flow passes whatever it did")
  }

  @Test func warnsAboutARunOfMoreActionsThanTheLimitWithoutAnAssertion() throws {
    let flow = try Self.flow(["tap", "type", "tap", "type", "tap", "tap", "assert"])
    #expect(flow.coverageWarnings == [.unassertedRun(["s1", "s2", "s3", "s4", "s5", "s6"])])
    #expect(
      "\(flow.coverageWarnings[0])"
        == "`s1` to `s6` are 6 actions with no assertion between them (more than 5)")
  }

  @Test func countsOnlyActionsTowardsARun() throws {
    // Five actions, with a scroll and a wait between them: not a long run.
    let flow = try Self.flow(["tap", "scroll", "tap", "wait", "tap", "tap", "tap", "assert"])
    #expect(flow.coverageWarnings.isEmpty)
  }

  @Test func aCalledFlowChecksForItsCaller() throws {
    #expect(try Self.flow(["tap", "tap", "tap", "call"]).coverageWarnings.isEmpty)
    #expect(try Self.flow(["call", "call"]).coverageWarnings.isEmpty)
  }

  @Test func aLongRunAtTheEndGetsBothWarnings() throws {
    let flow = try Self.flow(["assert", "tap", "tap", "tap", "tap", "tap", "tap"])
    #expect(
      flow.coverageWarnings == [
        .unassertedRun(["s2", "s3", "s4", "s5", "s6", "s7"]), .nothingAssertedAfter("s7"),
      ])
  }

  @Test func theLibraryWarnsWithEachFlowsFile() throws {
    let library = try FlowLibrary(files: [
      "weak.flow.yaml": try Self.yaml(["tap"], id: "weak"),
      "strong.flow.yaml": try Self.yaml(["tap", "assert"], id: "strong"),
    ])
    #expect(library.warnings.map(\.flowID) == ["weak"])
    #expect(
      library.warnings.map(\.description) == [
        """
        weak.flow.yaml: Nothing is asserted after `s1`, the last action: the flow passes \
        whatever it did
        """
      ])
  }

  /// A flow whose steps `s1`, `s2`… are these kinds of step.
  private static func flow(_ kinds: [String]) throws -> Flow {
    try Flow(yaml: yaml(kinds, id: "app.journey"))
  }

  private static func yaml(_ kinds: [String], id: String) throws -> String {
    var lines = ["crampet: 0", "id: \(id)", "name: Journey", "intent: Go somewhere", "steps:"]
    for (index, kind) in kinds.enumerated() {
      let action =
        switch kind {
        case "tap": #"tapOn: { selector: { id: "button" } }"#
        case "type": #"inputText: { selector: { id: "field" }, text: "hi" }"#
        case "assert": #"assertVisible: { selector: { id: "title" } }"#
        case "wait": #"waitFor: { selector: { id: "title" } }"#
        case "scroll": #"scrollUntilVisible: { selector: { id: "row" } }"#
        case "call": "runFlow: { ref: app.other }"
        default: throw Unknown(kind: kind)
        }
      lines += ["  - id: s\(index + 1)", "    intent: Step \(index + 1)", "    \(action)"]
    }
    return lines.joined(separator: "\n") + "\n"
  }

  private struct Unknown: Error { let kind: String }
}
