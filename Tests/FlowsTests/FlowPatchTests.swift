import CrampetPrimitives
import CrampetYAML
import Foundation
import Testing

@testable import CrampetFlows

/// The fixture's sign-in flow: s1 taps with a fallback, s4 is a grade B tap with a note, s6 a
/// locked assertion.
private func signIn() throws -> Flow { try Flow(yaml: try FixtureFlows.signInText()) }

/// A patch as an agent writes it: a JSON Patch document.
private func patch(_ json: String) throws -> FlowPatch {
  try JSONDecoder().decode(FlowPatch.self, from: Data(json.utf8))
}

/// The `FLOW_INVALID` message applying `json` to the sign-in flow throws.
private func failure(_ json: String) throws -> String {
  let flow = try signIn()
  let patch = try patch(json)
  let error = try #require(throws: CrampetError.self) { try patch.applied(to: flow) }
  #expect(error.code == .flowInvalid)
  return error.message
}

private func equals(_ text: String) -> ElementSelector.TextMatch {
  .equals(Template(literal: text))
}

private func selector(of step: Step?) -> ElementSelector? { step?.action.selector }

struct FlowPatchTests {
  // MARK: Selectors

  @Test func replacesAStepsSelector() throws {
    let patched = try patch(
      """
      [{ "op": "replace", "path": "/steps/{id=s4}/tapOn/selector",
         "value": { "id": "signIn.continue" } }]
      """
    ).applied(to: try signIn())

    #expect(
      selector(of: patched[step: "s4"])
        == (try ElementSelector(identifier: equals("signIn.continue"))))
    #expect(patched[step: "s4"]?.grade == .a)
    #expect(patched[step: "s4"]?.note == (try signIn())[step: "s4"]?.note)
  }

  @Test func addsReplacesAndRemovesASelectorsKeys() throws {
    let patched = try patch(
      """
      [
        { "op": "replace", "path": "/steps/{id=s4}/tapOn/selector/label", "value": "Sign in" },
        { "op": "add", "path": "/steps/{id=s4}/tapOn/selector/index", "value": 1 },
        { "op": "remove", "path": "/steps/{id=s4}/tapOn/selector/role" }
      ]
      """
    ).applied(to: try signIn())

    #expect(
      selector(of: patched[step: "s4"]) == (try ElementSelector(label: equals("Sign in"), index: 1))
    )
  }

  @Test func addsAndRemovesFallbacks() throws {
    let added = try patch(
      """
      [
        { "op": "add", "path": "/steps/{id=s4}/tapOn/fallbacks", "value": [{ "label": "Go" }] },
        { "op": "add", "path": "/steps/{id=s4}/tapOn/fallbacks/0", "value": { "text": "OK" } },
        { "op": "add", "path": "/steps/{id=s4}/tapOn/fallbacks/-", "value": { "point": { "x": 0.5, "y": 0.9 } } }
      ]
      """
    ).applied(to: try signIn())
    guard case .tapOn(let target) = added[step: "s4"]?.action else {
      Issue.record("s4 isn't a tap")
      return
    }
    #expect(
      target.fallbacks == [
        try ElementSelector(text: equals("OK")), try ElementSelector(label: equals("Go")),
        try ElementSelector(point: Point(x: 0.5, y: 0.9)),
      ])

    // An empty list doesn't read, as in a file: the key goes.
    #expect(
      try failure(#"[{ "op": "remove", "path": "/steps/{id=s1}/tapOn/fallbacks/0" }]"#)
        == "patched flow at /steps/{id=s1}/tapOn/fallbacks: `fallbacks` is empty")
    let removed = try patch(#"[{ "op": "remove", "path": "/steps/{id=s1}/tapOn/fallbacks" }]"#)
      .applied(to: try signIn())
    #expect(!removed.yaml.contains("fallbacks"))
  }

  /// The cheapest heal (docs/07-healing.md): a step that passed through its fallback.
  @Test func promotesAFallbackToTheSelector() throws {
    let patched = try patch(
      """
      [{ "op": "move", "from": "/steps/{id=s1}/tapOn/fallbacks/0",
         "path": "/steps/{id=s1}/tapOn/selector" },
       { "op": "remove", "path": "/steps/{id=s1}/tapOn/fallbacks" }]
      """
    ).applied(to: try signIn())

    guard case .tapOn(let target) = patched[step: "s1"]?.action else {
      Issue.record("s1 isn't a tap")
      return
    }
    #expect(target.selector == (try ElementSelector(role: .button, label: equals("Sign in"))))
    #expect(target.fallbacks.isEmpty)
  }

  // MARK: Steps

  @Test func addsAStepBeforeTheOneItNamesOrAtTheEnd() throws {
    let patched = try patch(
      """
      [
        { "op": "add", "path": "/steps/{id=s5}",
          "value": { "id": "s4b", "intent": "Wait for the home screen",
                     "waitFor": { "selector": { "id": "home.title" } } } },
        { "op": "add", "path": "/steps/-",
          "value": { "id": "s7", "intent": "Sign out", "tapOn": { "selector": { "id": "settings.signOut" } } } }
      ]
      """
    ).applied(to: try signIn())

    #expect(patched.steps.map(\.id) == ["s1", "s2", "s3", "s4", "s4b", "s5", "s6", "s7"])
    #expect(patched[step: "s4b"]?.action.kind == .waitFor)
  }

  @Test func removesReplacesAndMovesSteps() throws {
    let patched = try patch(
      """
      [
        { "op": "remove", "path": "/steps/{id=s2}" },
        { "op": "replace", "path": "/steps/{id=s3}",
          "value": { "id": "s3", "intent": "Use the saved password", "tapOn": { "selector": { "id": "signIn.saved" } } } },
        { "op": "move", "from": "/steps/{id=s5}", "path": "/steps/{id=s4}" }
      ]
      """
    ).applied(to: try signIn())

    #expect(patched.steps.map(\.id) == ["s1", "s3", "s5", "s4", "s6"])
    #expect(patched[step: "s3"]?.intent == "Use the saved password")
  }

  @Test func copiesAndTests() throws {
    let patched = try patch(
      """
      [
        { "op": "test", "path": "/steps/{id=s6}/locked", "value": true },
        { "op": "test", "path": "/steps/{id=s4}/tapOn/selector", "value": { "label": "Continue", "role": "button" } },
        { "op": "copy", "from": "/steps/{id=s1}/tapOn/fallbacks", "path": "/steps/{id=s5}/tapOn/fallbacks" }
      ]
      """
    ).applied(to: try signIn())

    guard case .tapOn(let target) = patched[step: "s5"]?.action else {
      Issue.record("s5 isn't a tap")
      return
    }
    #expect(target.fallbacks == [try ElementSelector(role: .button, label: equals("Sign in"))])
  }

  @Test func appliesNoOperationsToTheSameFlow() throws {
    #expect(try FlowPatch([]).applied(to: try signIn()) == (try signIn()))
  }

  /// D23: a proposal keeps its base's canonical text; the patch applies to that text read back, and
  /// a flow edited since then shows as a different text.
  @Test func appliesToItsBaseKeptAsCanonicalText() throws {
    let base = try signIn().yaml
    let patch = FlowPatch([.replace(.step("s4", "intent"), .string("Tap Continue"))])

    #expect(try patch.applied(to: Flow(yaml: base)) == (try patch.applied(to: signIn())))
    let edited = try FlowPatch([.replace(.step("s5", "intent"), .string("Open Settings"))])
      .applied(to: try signIn())
    #expect(edited.yaml != base)
  }

  // MARK: Patches that don't apply

  @Test func namesTheOperationThatDoesntApply() throws {
    #expect(
      try failure(
        """
        [{ "op": "test", "path": "/name", "value": "Sign in and open Settings" },
         { "op": "remove", "path": "/steps/{id=s9}" }]
        """) == "Patch operation 2 (remove /steps/{id=s9}): No step has the id s9")
    #expect(
      try failure(#"[{ "op": "replace", "path": "/steps/{id=s4}/tapOn/target", "value": {} }]"#)
        == """
        Patch operation 1 (replace /steps/{id=s4}/tapOn/target): \
        `/steps/{id=s4}/tapOn/target` doesn't exist
        """)
    #expect(
      try failure(#"[{ "op": "add", "path": "/steps/{id=s4}/intent/x", "value": 1 }]"#)
        == """
        Patch operation 1 (add /steps/{id=s4}/intent/x): \
        `/steps/{id=s4}/intent` has no `x`: it's "Submit the sign-in form"
        """)
    #expect(
      try failure(#"[{ "op": "test", "path": "/steps/{id=s6}/locked", "value": false }]"#)
        == "Patch operation 1 (test /steps/{id=s6}/locked): `/steps/{id=s6}/locked` is true, not false"
    )
  }

  @Test func refusesToAddressStepsByPosition() throws {
    let flow = try signIn()
    let error = try #require(throws: CrampetError.self) {
      try FlowPatch([.remove(FlowPatch.Pointer("/steps/0"))]).applied(to: flow)
    }
    #expect(
      error.message
        == "Patch operation 1 (remove /steps/0): Steps are addressed by id, not by position: `/steps/{id=…}`"
    )
    #expect(error.hint == "To add a step at the end, use `/steps/-`")
  }

  @Test func refusesIndicesOutsideAList() throws {
    #expect(
      try failure(#"[{ "op": "remove", "path": "/steps/{id=s1}/tapOn/fallbacks/1" }]"#)
        .hasSuffix("`/steps/{id=s1}/tapOn/fallbacks` has no item `1`"))
    #expect(
      try failure(#"[{ "op": "remove", "path": "/steps/{id=s1}/tapOn/fallbacks/01" }]"#)
        .hasSuffix("has no item `01`"))
    #expect(
      try failure(#"[{ "op": "remove", "path": "/steps/-" }]"#)
        .hasSuffix("`/steps/-` is past the end: only `add`, `move` and `copy` go there"))
  }

  @Test func refusesMovingAValueIntoItselfAndRemovingTheFlow() throws {
    #expect(
      try failure(
        #"[{ "op": "move", "from": "/steps/{id=s1}/tapOn", "path": "/steps/{id=s1}/tapOn/x" }]"#
      ).hasSuffix(
        "`/steps/{id=s1}/tapOn/x` is inside `/steps/{id=s1}/tapOn`, so it can't be moved there"))
    #expect(
      try failure(#"[{ "op": "remove", "path": "" }]"#)
        == "Patch operation 1 (remove ): The whole flow can't be removed")
  }

  // MARK: Re-validation

  @Test func readsThePatchedFlowAsStrictlyAsAFile() throws {
    #expect(
      try failure(#"[{ "op": "remove", "path": "/steps/{id=s4}/tapOn/selector" }]"#)
        == "patched flow at /steps/{id=s4}/tapOn: `selector` is missing")
    #expect(
      try failure(#"[{ "op": "add", "path": "/steps/{id=s4}/tapOn/selectr", "value": {} }]"#)
        == "patched flow at /steps/{id=s4}/tapOn/selectr: Unknown key `selectr` in tapOn")
    // A number written as text is text, as in a file.
    #expect(
      try failure(#"[{ "op": "add", "path": "/steps/{id=s4}/timeoutMs", "value": "500" }]"#)
        == #"patched flow at /steps/{id=s4}/timeoutMs: Expected a whole number, found text `500`"#)
    #expect(
      try failure(#"[{ "op": "replace", "path": "/crampet", "value": 1 }]"#)
        == "patched flow at /crampet: This Crampet reads flow format 0, not 1")
  }

  @Test func checksTheFlowsInvariants() throws {
    #expect(
      try failure(#"[{ "op": "replace", "path": "/steps/{id=s4}/tapOn/selector", "value": {} }]"#)
        == "patched flow at /steps/{id=s4}/tapOn/selector: A selector needs at least one key")
    #expect(
      try failure(#"[{ "op": "add", "path": "/steps/{id=s6}/optional", "value": true }]"#)
        == "patched flow at /steps/{id=s6}: A locked step can't be optional")
    #expect(
      try failure(#"[{ "op": "copy", "from": "/steps/{id=s1}", "path": "/steps/-" }]"#)
        == "patched flow: Two steps have the id `s1`")
  }

  // MARK: JSON

  @Test func roundTripsThroughJSON() throws {
    let json = """
      [
        { "op": "add", "path": "/steps/{id=s4}/note", "value": null },
        { "op": "move", "from": "/steps/{id=s5}", "path": "/steps/-" },
        { "op": "test", "path": "/steps/{id=s1}/tapOn/fallbacks/0/label", "value": "Sign in", "x": 1 }
      ]
      """
    let decoded = try patch(json)

    #expect(
      decoded.operations == [
        .add(.step("s4", "note"), .null),
        .move(from: .step("s5"), to: try FlowPatch.Pointer("/steps/-")),
        .test(.step("s1", "tapOn", "fallbacks", "0", "label"), .string("Sign in")),
      ])
    let encoded = try JSONEncoder().encode(decoded)
    #expect(try JSONDecoder().decode(FlowPatch.self, from: encoded) == decoded)
  }

  @Test func refusesMalformedOperations() throws {
    #expect(throws: DecodingError.self) { try patch(#"[{ "op": "rename", "path": "/name" }]"#) }
    #expect(throws: DecodingError.self) { try patch(#"[{ "op": "add", "path": "/name" }]"#) }
    #expect(throws: DecodingError.self) { try patch(#"[{ "op": "move", "path": "/name" }]"#) }
    #expect(throws: DecodingError.self) {
      try patch(#"[{ "op": "remove", "path": "steps/{id=s1}" }]"#)
    }
  }

  // MARK: Pointers

  @Test func parsesAndSpellsPointers() throws {
    let pointer = try FlowPatch.Pointer("/steps/{id=s4}/tapOn/selector")
    #expect(pointer.step == "s4")
    #expect(pointer.tokensInStep == ["tapOn", "selector"])
    #expect(pointer == .step("s4", "tapOn", "selector"))
    #expect(try FlowPatch.Pointer("/steps/{id=s4}").tokensInStep?.isEmpty == true)
    #expect(try FlowPatch.Pointer("/name").step == nil)

    let escaped = try FlowPatch.Pointer("/a~1b/c~0d/~01")
    #expect(escaped.tokens == ["a/b", "c~d", "~1"])
    #expect(escaped.description == "/a~1b/c~0d/~01")
    #expect(try FlowPatch.Pointer("").tokens.isEmpty)
    #expect(throws: CrampetError.self) { try FlowPatch.Pointer("/a~2") }
    #expect(throws: CrampetError.self) { try FlowPatch.Pointer("a") }
  }
}
