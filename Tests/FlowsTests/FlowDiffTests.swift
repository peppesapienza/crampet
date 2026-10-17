import CrampetYAML
import Testing

@testable import CrampetFlows

private func signIn() throws -> Flow { try Flow(yaml: try FixtureFlows.signInText()) }

struct FlowDiffTests {
  @Test func isEmptyForTheSameFlow() throws {
    let diff = FlowDiff(from: try signIn(), to: try signIn())
    #expect(diff.isEmpty)
    #expect(diff.unified(path: "a.flow.yaml") == "")
  }

  /// A selector heal changes one line of the canonical text.
  @Test func showsAChangedSelectorAsOneLine() throws {
    let base = try signIn()
    let patched = try FlowPatch([
      .replace(.step("s4", "tapOn", "selector"), .mapping(["id": .string("signIn.continue")]))
    ]).applied(to: base)

    #expect(
      FlowDiff(from: base, to: patched)
        .unified(path: ".crampet/flows/auth/sign-in-open-settings.flow.yaml") == """
          --- a/.crampet/flows/auth/sign-in-open-settings.flow.yaml
          +++ b/.crampet/flows/auth/sign-in-open-settings.flow.yaml
          @@ -26,7 +26,7 @@
             - id: s4
               intent: Submit the sign-in form
               tapOn:
          -      selector: { role: button, label: "Continue" }
          +      selector: { id: "signIn.continue" }
               note: "Grade B: the Continue button has no accessibilityIdentifier yet"
             - id: s5
               intent: Open the Settings tab

          """)
  }

  @Test func countsAddedLinesAtTheEnd() throws {
    let base = try signIn()
    let patched = try FlowPatch([
      .add(
        try FlowPatch.Pointer("/steps/-"),
        .mapping([
          "id": .string("s7"), "intent": .string("Sign out"),
          "tapOn": .mapping(["selector": .mapping(["id": .string("settings.signOut")])]),
        ]))
    ]).applied(to: base)
    let diff = FlowDiff(from: base, to: patched, context: 1)

    #expect(diff.hunks.count == 1)
    #expect(
      diff.unified(path: "f.flow.yaml") == """
        --- a/f.flow.yaml
        +++ b/f.flow.yaml
        @@ -40,1 +40,5 @@
             locked: true
        +  - id: s7
        +    intent: Sign out
        +    tapOn:
        +      selector: { id: "settings.signOut" }

        """)
  }

  /// Changes further apart than twice the context are separate hunks; closer ones share one.
  @Test func splitsDistantChangesIntoHunks() throws {
    let base = try signIn()
    let patched = try FlowPatch([
      .replace(.step("s1", "intent"), .string("Open sign-in")),
      .replace(.step("s6", "intent"), .string("Settings is shown")),
    ]).applied(to: base)

    let apart = FlowDiff(from: base, to: patched)
    #expect(apart.hunks.map(\.baseStart) == [9, 34])
    #expect(apart.hunks.map(\.baseCount) == [7, 7])
    #expect(apart.hunks.map(\.patchedCount) == [7, 7])
    #expect(FlowDiff(from: base, to: patched, context: 13).hunks.count == 1)
  }

  @Test func showsARemovedStepAgainstTheBaseText() throws {
    let base = try signIn().yaml
    let patched = try FlowPatch([.remove(.step("s5"))]).applied(to: try Flow(yaml: base))
    let diff = FlowDiff(base: base, patched: patched.yaml, context: 0)

    #expect(
      diff.hunks == [
        FlowDiff.Hunk(
          baseStart: 31, patchedStart: 31,
          lines: [
            .removed("  - id: s5"), .removed("    intent: Open the Settings tab"),
            .removed("    tapOn:"), .removed(#"      selector: { role: tab, label: "Settings" }"#),
            .removed(
              #"    note: "A tab-bar item's identifier is its SF Symbol's name (gear); tab.settings is on the tab's content""#
            ),
          ])
      ])
    #expect(diff.unified(path: "f").contains("@@ -31,5 +30,0 @@"))
  }
}
