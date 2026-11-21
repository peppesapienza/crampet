import Testing

@testable import CrampetWorkspace

/// What the Synthesiser pass changed, by step: the review's cases the fixture doesn't reach.
struct SynthesisReviewTests {
  static func flow(name: String = "Sign in", _ steps: String) -> String {
    """
    crampet: 0
    id: auth.sign-in
    name: \(name)
    intent: Sign in
    steps:
    \(steps)
    """
  }

  static let tapA = """
      - id: s1
        intent: Tap A
        tapOn:
          selector: { id: "a" }
    """
  static let tapB = """
      - id: s2
        intent: Tap B
        tapOn:
          selector: { id: "b" }
    """
  static let tapC = """
      - id: s3
        intent: Tap C
        tapOn:
          selector: { id: "c" }
    """

  @Test func aPrunedDetourShowsWhereItWas() {
    let review = SynthesisReview(
      from: Self.flow([Self.tapA, Self.tapB, Self.tapC].joined(separator: "\n")),
      to: Self.flow(name: "Sign in with email", [Self.tapA, Self.tapC].joined(separator: "\n")))
    #expect(review.flowFields == ["name"])
    #expect(
      review.changes == [
        .init(id: "s2", kind: .removed, intent: "Tap B", was: nil, action: "tapOn")
      ])
    #expect(review.removed == 1)
    #expect(!review.isEmpty)
  }

  @Test func theLastStepRemovedComesLast() {
    let review = SynthesisReview(
      from: Self.flow([Self.tapA, Self.tapB].joined(separator: "\n")), to: Self.flow(Self.tapA))
    #expect(review.changes.map(\.id) == ["s2"])
  }

  @Test func aStepMadeOptionalNamesTheField() {
    let optional = Self.tapA.replacingOccurrences(
      of: "    intent: Tap A", with: "    intent: Tap A\n    optional: true")
    let review = SynthesisReview(from: Self.flow(Self.tapA), to: Self.flow(optional))
    #expect(review.changes.map(\.kind) == [.changed(fields: ["optional"])])
    #expect(review.changes.first?.was == nil)
  }

  @Test func anUnchangedDraftIsEmpty() {
    let review = SynthesisReview(from: Self.flow(Self.tapA), to: Self.flow(Self.tapA))
    #expect(review.isEmpty)
    #expect(review.changes.isEmpty)
  }

  @Test func textThatIsntAFlowStillDiffsByLine() {
    let review = SynthesisReview(from: "a\nb\n", to: "a\nc\n")
    #expect(review.changes.isEmpty)
    #expect(!review.isEmpty)
  }
}
