import CrampetFlows
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetAuthoring

/// A draft with one step of each kind a review meets: s0 runs a reused flow, s1 taps with a
/// fallback, s3 has the Synthesizer's note, s4 is locked, s6 and s7 are assertions.
private let draft = """
  crampet: 0
  id: shop.checkout
  name: Checkout
  intent: Buy the first product
  tags: [shop]
  steps:
    - id: s0
      intent: Run auth.sign-in
      runFlow:
        ref: auth.sign-in
    - id: s1
      intent: Tap “First product”
      tapOn:
        selector: { id: "products.first" }
        fallbacks: [{ role: button, label: "First product" }]
    - id: s2
      intent: Enter the coupon code
      inputText:
        selector: { id: "checkout.coupon" }
        text: "SAVE10"
    - id: s3
      intent: Bring the pay button into view
      scrollUntilVisible:
        selector: { id: "checkout.pay" }
      note: "Scrolled 3 times"
    - id: s4
      intent: Pay
      tapOn:
        selector: { id: "checkout.pay" }
      locked: true
    - id: s5
      intent: Wait for the receipt
      waitFor:
        selector: { id: "order.receipt" }
      timeoutMs: 20000
    - id: s6
      intent: The order is confirmed
      assertVisible:
        selector: { id: "order.confirmed" }
    - id: s7
      intent: The confirmation names the order
      assertText:
        selector: { id: "order.title" }
        equals: "Order 1"
  """

/// One JSON Patch operation; `value` is JSON text.
private func op(_ name: String, _ path: String, _ value: String? = nil) -> String {
  let value = value.map { ", \"value\": \($0)" } ?? ""
  return "{ \"op\": \"\(name)\", \"path\": \"\(path)\"\(value) }"
}

private func move(from: String, to path: String) -> String {
  "{ \"op\": \"move\", \"from\": \"\(from)\", \"path\": \"\(path)\" }"
}

/// `operations`, each a JSON Patch operation, checked against `flow` (the draft by default).
private func review(_ operations: [String], on flow: String = draft) throws -> ReviewPatch {
  let patch = try JSONDecoder().decode(
    FlowPatch.self, from: Data("[\(operations.joined(separator: ","))]".utf8))
  return try ReviewPatch(patch, on: try Flow(yaml: flow))
}

private func review(_ operations: String...) throws -> ReviewPatch {
  try review(operations)
}

/// The violation checking `operations` against `flow` throws.
private func violation(_ operations: [String], on flow: String = draft) -> ReviewPatch.Violation? {
  do {
    let reviewed = try review(operations, on: flow)
    Issue.record("Expected a violation, got \(reviewed.reviewed.yaml)")
  } catch let violation as ReviewPatch.Violation {
    return violation
  } catch {
    // The test's own draft or patch doesn't read.
    Issue.record(error)
  }
  return nil
}

private func violation(_ operations: String...) -> ReviewPatch.Violation? {
  violation(operations)
}

private let newAssertion = """
  { "id": "a1", "intent": "The total shows", "assertVisible": { "selector": { "id": "order.total" } } }
  """

struct ReviewPatchTests {
  // MARK: - What a review may change

  @Test func anEmptyPatchKeepsTheDraft() throws {
    let reviewed = try review()
    #expect(reviewed.reviewed == reviewed.draft)
  }

  @Test func rewordsTheFlowAndItsSteps() throws {
    let reviewed = try review(
      op("replace", "/name", #""Check out the first product""#),
      op("replace", "/intent", #""Buy the first product and see it confirmed""#),
      op("replace", "/steps/{id=s1}/intent", #""Open the first product""#),
      op("add", "/steps/{id=s2}/note", #""The coupon is the test store's""#),
      op("replace", "/steps/{id=s6}/intent", #""The order shows as confirmed""#),
      op("add", "/steps/{id=s7}/note", #""The fixture's first order""#))
    #expect(reviewed.reviewed.name == "Check out the first product")
    #expect(reviewed.reviewed[step: "s1"]?.intent == "Open the first product")
    #expect(reviewed.reviewed[step: "s6"]?.intent == "The order shows as confirmed")
    #expect(reviewed.reviewed[step: "s7"]?.note == "The fixture's first order")
  }

  @Test func flagsAnActionOptional() throws {
    let reviewed = try review(op("add", "/steps/{id=s3}/optional", "true"))
    #expect(reviewed.reviewed[step: "s3"]?.isOptional == true)
  }

  @Test func changesAnActionsSelectors() throws {
    let reviewed = try review(
      op(
        "replace", "/steps/{id=s1}/tapOn/selector",
        #"{ "role": "button", "label": "First product" }"#),
      op("replace", "/steps/{id=s1}/tapOn/fallbacks", #"[{ "id": "products.first" }]"#))
    guard case .tapOn(let target) = reviewed.reviewed[step: "s1"]?.action else {
      Issue.record("s1 should still tap")
      return
    }
    #expect(
      target.fallbacks == [try ElementSelector(identifier: .equals(try Template("products.first")))]
    )
  }

  @Test func addsAssertions() throws {
    let reviewed = try review(
      op("add", "/steps/-", newAssertion),
      op(
        "add", "/steps/{id=s6}",
        #"{ "id": "a2", "intent": "The spinner is gone", "assertNotVisible": { "selector": { "id": "checkout.spinner" } } }"#
      ))
    #expect(
      reviewed.reviewed.steps.map(\.id) == [
        "s0", "s1", "s2", "s3", "s4", "s5", "a2", "s6", "s7", "a1",
      ])
  }

  @Test func dropsAFallback() throws {
    let reviewed = try review(op("remove", "/steps/{id=s1}/tapOn/fallbacks"))
    guard case .tapOn(let target) = reviewed.reviewed[step: "s1"]?.action else {
      Issue.record("s1 should still tap")
      return
    }
    #expect(target.fallbacks.isEmpty)
  }

  // MARK: - Selectors and notes stay the draft's

  @Test func refusesASelectorTheStepDidNotHave() {
    #expect(
      violation(op("replace", "/steps/{id=s1}/tapOn/selector", #"{ "label": "Buy now" }"#))
        == .addsSelector("s1"))
    #expect(
      violation(op("add", "/steps/{id=s2}/inputText/fallbacks", #"[{ "label": "Coupon" }]"#))
        == .addsSelector("s2"))
    #expect(
      violation(op("replace", "/steps/{id=s5}/waitFor/selector", #"{ "id": "checkout.progress" }"#))
        == .changesStep("s5", "waitFor"))
  }

  @Test func refusesChangingTheDraftsNote() {
    #expect(
      violation(op("replace", "/steps/{id=s3}/note", #""Scrolls to Pay""#)) == .changesNote("s3"))
    #expect(violation(op("remove", "/steps/{id=s3}/note")) == .changesNote("s3"))
  }

  // MARK: - Assertions stay (boundary 6)

  @Test(arguments: ["s6", "s7"])
  func refusesRemovingAnAssertion(id: String) {
    #expect(violation(op("remove", "/steps/{id=\(id)}")) == .removesStep(Step.ID(rawValue: id)))
  }

  @Test func refusesReplacingAnAssertionWithAnotherStep() {
    // Same id, so it reads as the same step changed, not as one removed.
    let replacement = """
      { "id": "s6", "intent": "The order is confirmed", "waitFor": { "selector": { "id": "order.confirmed" } } }
      """
    #expect(
      violation(op("replace", "/steps/{id=s6}", replacement))
        == .changesAssertion("s6", "assertVisible"))
  }

  @Test func refusesLooseningAnAssertedText() {
    #expect(
      violation(
        op("remove", "/steps/{id=s7}/assertText/equals"),
        op("add", "/steps/{id=s7}/assertText/contains", #""Order""#))
        == .changesAssertion("s7", "assertText"))
  }

  @Test func refusesRetargetingAnAssertion() {
    #expect(
      violation(op("replace", "/steps/{id=s6}/assertVisible/selector", #"{ "id": "app.root" }"#))
        == .changesAssertion("s6", "assertVisible"))
  }

  @Test func refusesTurningAnAssertionIntoItsOpposite() {
    #expect(
      violation(move(from: "/steps/{id=s6}/assertVisible", to: "/steps/{id=s6}/assertNotVisible"))
        == .changesAssertion("s6", "assertVisible"))
  }

  @Test func refusesGivingAnAssertionMoreTime() {
    #expect(
      violation(op("add", "/steps/{id=s6}/timeoutMs", "60000"))
        == .changesAssertion("s6", "timeoutMs"))
  }

  @Test func refusesTouchingALockedStep() {
    #expect(
      violation(op("replace", "/steps/{id=s4}/intent", #""Pay for the order""#))
        == .changesLockedStep("s4"))
    #expect(violation(op("remove", "/steps/{id=s4}")) == .removesStep("s4"))
  }

  @Test func refusesLockingAStep() {
    #expect(
      violation(op("add", "/steps/{id=s1}/locked", "true")) == .changesStep("s1", "locked"))
    let locked = """
      { "id": "a1", "intent": "The total shows", "assertVisible": { "selector": { "id": "order.total" } }, "locked": true }
      """
    #expect(violation(op("add", "/steps/-", locked)) == .addsLockedStep("a1"))
  }

  // MARK: - Actions stay as recorded

  @Test func prunesADetour() throws {
    let reviewed = try review(op("remove", "/steps/{id=s2}"), op("remove", "/steps/{id=s3}"))
    #expect(reviewed.reviewed.steps.map(\.id) == ["s0", "s1", "s4", "s5", "s6", "s7"])
  }

  @Test func refusesRemovingWhatShapesTheNextSteps() {
    let flow = """
      crampet: 0
      id: shop.relaunch
      name: Relaunch
      intent: Relaunch and allow notifications
      steps:
        - id: s1
          intent: Relaunch the app
          launchApp: {}
        - id: s2
          intent: Allow notifications
          handleAlert:
            action: accept
        - id: s3
          intent: Wait for home
          waitFor:
            selector: { id: "home.title" }
        - id: s4
          intent: Home shows
          assertVisible:
            selector: { id: "home.title" }
      """
    for id in ["s1", "s2", "s3"] {
      #expect(
        violation([op("remove", "/steps/{id=\(id)}")], on: flow)
          == .removesStep(Step.ID(rawValue: id)))
    }
  }

  @Test func refusesRemovingAReusedFlow() {
    #expect(violation(op("remove", "/steps/{id=s0}")) == .removesStep("s0"))
  }

  @Test func refusesReorderingAfterPruning() {
    #expect(
      violation(op("remove", "/steps/{id=s2}"), move(from: "/steps/{id=s3}", to: "/steps/{id=s1}"))
        == .reordersSteps)
  }

  @Test func refusesReusingARemovedStepsID() {
    let reused = """
      { "id": "s2", "intent": "The coupon applies", "assertVisible": { "selector": { "id": "checkout.discount" } } }
      """
    #expect(
      violation(op("remove", "/steps/{id=s2}"), op("add", "/steps/-", reused)) == .reusesID("s2"))
  }

  // MARK: - Negative checks keep their actions

  private static let negativeCheck = """
    { "id": "a1", "intent": "No error shows", "assertNotVisible": { "selector": { "id": "checkout.error" } } }
    """

  @Test func refusesPruningAnActionBeforeANegativeCheck() {
    #expect(
      violation(op("remove", "/steps/{id=s2}"), op("add", "/steps/-", Self.negativeCheck))
        == .weakensNegativeCheck("s2", check: "a1"))
  }

  @Test func refusesMakingAnActionOptionalBeforeANegativeCheck() {
    #expect(
      violation(
        op("add", "/steps/{id=s3}/optional", "true"), op("add", "/steps/-", Self.negativeCheck))
        == .weakensNegativeCheck("s3", check: "a1"))
  }

  @Test func aWaitForAbsentIsANegativeCheck() {
    let flow = """
      crampet: 0
      id: shop.pay
      name: Pay
      intent: Pay and wait for the spinner to go
      steps:
        - id: s1
          intent: Pay
          tapOn:
            selector: { id: "checkout.pay" }
        - id: s2
          intent: Wait for the payment to finish
          waitFor:
            selector: { id: "checkout.spinner" }
            state: absent
        - id: s3
          intent: The order is confirmed
          assertVisible:
            selector: { id: "order.confirmed" }
      """
    #expect(
      violation([op("remove", "/steps/{id=s1}")], on: flow)
        == .weakensNegativeCheck("s1", check: "s2"))
  }

  @Test func prunesAnActionAfterTheLastNegativeCheck() throws {
    let reviewed = try review(
      op("add", "/steps/{id=s1}", Self.negativeCheck), op("remove", "/steps/{id=s2}"))
    #expect(reviewed.reviewed.steps.map(\.id) == ["s0", "a1", "s1", "s3", "s4", "s5", "s6", "s7"])
  }

  @Test func refusesRemovingEveryAssertionWithTheActions() {
    // Pruning actions never takes a check with it.
    #expect(
      violation(
        op("remove", "/steps/{id=s1}"), op("remove", "/steps/{id=s6}"),
        op("remove", "/steps/{id=s7}")) == .removesStep("s6"))
  }

  @Test func refusesReorderingSteps() {
    #expect(
      violation(move(from: "/steps/{id=s2}", to: "/steps/{id=s1}")) == .reordersSteps)
  }

  @Test func refusesAddingAnAction() {
    let tap = #"{ "id": "x1", "intent": "Tap Done", "tapOn": { "selector": { "id": "done" } } }"#
    #expect(violation(op("add", "/steps/-", tap)) == .addsAction("x1", "tapOn"))
  }

  @Test func refusesChangingWhatAnActionDoes() {
    #expect(
      violation(op("replace", "/steps/{id=s2}/inputText/text", #""FREE100""#))
        == .changesStep("s2", "inputText"))
    #expect(
      violation(op("add", "/steps/{id=s3}/scrollUntilVisible/direction", #""up""#))
        == .changesStep("s3", "scrollUntilVisible"))
    #expect(
      violation(op("add", "/steps/{id=s5}/waitFor/state", #""absent""#))
        == .changesStep("s5", "waitFor"))
    #expect(
      violation(op("replace", "/steps/{id=s5}/timeoutMs", "1000"))
        == .changesStep("s5", "timeoutMs"))
  }

  @Test func refusesChangingTheFlowsOwnFields() {
    #expect(violation(op("replace", "/id", #""shop.buy""#)) == .changesFlow("id"))
    #expect(violation(op("remove", "/tags")) == .changesFlow("tags"))
  }

  @Test func refusesAPatchThatDoesNotApply() {
    guard case .doesNotApply(let error) = violation(op("remove", "/steps/{id=s9}")) else {
      Issue.record("Expected doesNotApply")
      return
    }
    #expect(error.code == .flowInvalid)
  }

  @Test func violationsSayWhy() {
    #expect(
      ReviewPatch.Violation.changesAssertion("s6", "assertVisible").description.contains(
        "never drop, retarget or loosen"))
  }
}
