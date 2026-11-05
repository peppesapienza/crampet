import CrampetFlows
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetHealing

/// A checkout with one step of each kind a heal meets: s1 taps with a fallback, s4 is a locked tap,
/// s6 and s7 are assertions.
private let checkout = """
  crampet: 0
  id: shop.checkout
  name: Check out
  intent: Buy the first product and see the order confirmed
  tags: [shop]
  steps:
    - id: s1
      intent: Open the first product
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
    - id: s4
      intent: Pay
      tapOn:
        selector: { id: "checkout.pay" }
      locked: true
    - id: s5
      intent: Wait for the payment to finish
      waitFor:
        selector: { id: "checkout.spinner" }
        state: absent
    - id: s6
      intent: The order is confirmed
      assertVisible:
        selector: { id: "order.confirmed" }
    - id: s7
      intent: The confirmation names the order
      assertText:
        selector: { id: "order.title" }
        contains: "Order"
  """

/// One JSON Patch operation; `value` is JSON text.
private func op(_ name: String, _ path: String, _ value: String? = nil) -> String {
  let value = value.map { ", \"value\": \($0)" } ?? ""
  return "{ \"op\": \"\(name)\", \"path\": \"\(path)\"\(value) }"
}

/// `operations`, each a JSON Patch operation, checked against the checkout.
private func heal(
  _ operations: [String], maxOperations: Int = HealPatch.defaultMaxOperations
) throws(HealPatch.Violation) -> HealPatch {
  let flow: Flow
  let patch: FlowPatch
  do {
    flow = try Flow(yaml: checkout)
    patch = try JSONDecoder().decode(
      FlowPatch.self, from: Data("[\(operations.joined(separator: ","))]".utf8))
  } catch {
    // The test's own flow or patch doesn't read: record that, and fail the check too.
    Issue.record(error)
    throw .changesNothing
  }
  return try HealPatch(patch, on: flow, maxOperations: maxOperations)
}

private func heal(
  _ operations: String..., maxOperations: Int = HealPatch.defaultMaxOperations
) throws(HealPatch.Violation) -> HealPatch {
  try heal(operations, maxOperations: maxOperations)
}

/// The violation checking `operations` throws.
private func violation(_ operations: String...) -> HealPatch.Violation? {
  do throws(HealPatch.Violation) {
    let healed = try heal(operations)
    Issue.record("Expected a violation, got \(healed.changes)")
    return nil
  } catch {
    return error
  }
}

/// A step `{ "id": id, "intent": …, <fields> }`, as JSON.
private func step(_ id: String, _ fields: String) -> String {
  "{ \"id\": \"\(id)\", \"intent\": \"Reach the same place\", \(fields) }"
}

private let waitStep = op(
  "add", "/steps/{id=s4}",
  step("s3b", #""waitFor": { "selector": { "id": "checkout.pay" } }"#))

/// s1 waiting for the product instead of tapping it.
private let firstProductAsAWait = """
  { "id": "s1", "intent": "Open the first product",
    "waitFor": { "selector": { "id": "products.first" } } }
  """

struct HealPatchTests {
  // MARK: What a heal may change

  @Test func replacesAStepsSelector() throws {
    let healed = try heal(
      op("replace", "/steps/{id=s1}/tapOn/selector", #"{ "id": "product.0" }"#))
    #expect(healed.changes == [.selector])
    #expect(healed.patched[step: "s1"]?.grade == .a)
  }

  @Test func addsAFallback() throws {
    let healed = try heal(op("add", "/steps/{id=s1}/tapOn/fallbacks/-", #"{ "text": "Mug" }"#))
    #expect(healed.changes == [.fallback])
  }

  @Test func replacesTheSelectorsOfAFieldAndAWait() throws {
    let healed = try heal(
      op("replace", "/steps/{id=s2}/inputText/selector/id", #""coupon""#),
      op("replace", "/steps/{id=s5}/waitFor/selector/id", #""spinner""#))
    #expect(healed.changes == [.selector])
  }

  @Test func changesHowAStepScrolls() throws {
    let healed = try heal(
      op("add", "/steps/{id=s3}/scrollUntilVisible/direction", #""up""#),
      op("add", "/steps/{id=s3}/scrollUntilVisible/maxScrolls", "20"))
    #expect(healed.changes == [.scroll])
  }

  @Test func insertsAWait() throws {
    let healed = try heal(waitStep)
    #expect(healed.changes == [.waitFor])
    #expect(healed.patched.steps.map(\.id) == ["s1", "s2", "s3", "s3b", "s4", "s5", "s6", "s7"])
  }

  @Test func insertsAnOptionalDismissal() throws {
    let healed = try heal(
      op(
        "add", "/steps/{id=s2}",
        step("s1b", #""optional": true, "tapOn": { "selector": { "id": "promo.close" } }"#)))
    #expect(healed.changes == [.optionalStep])
  }

  @Test func insertsStepsThroughANewScreen() throws {
    let healed = try heal(
      op("add", "/steps/{id=s2}", step("s1b", #""tapOn": { "selector": { "id": "size.m" } }"#)),
      op(
        "add", "/steps/{id=s2}",
        step("s1c", #""assertVisible": { "selector": { "id": "basket.item" } }"#)))
    #expect(healed.changes == [.insertSteps])
    #expect(healed.patched.steps.count { $0.action.isAssertion } == 3)
  }

  @Test func removesAllFallbacksByTheirKey() throws {
    let healed = try heal(op("remove", "/steps/{id=s1}/tapOn/fallbacks"))
    #expect(healed.changes == [.fallback])
  }

  @Test func removingTheLastFallbackByIndexLeavesAnEmptyListAndDoesNotApply() {
    guard
      case .doesNotApply(let error) = violation(op("remove", "/steps/{id=s1}/tapOn/fallbacks/0"))
    else {
      Issue.record("Expected doesNotApply")
      return
    }
    #expect(error.message.contains("`fallbacks` is empty"))
  }

  @Test func collectsEveryChangeUpToTheLimit() throws {
    let healed = try heal(
      op("test", "/steps/{id=s1}/intent", #""Open the first product""#),
      op("replace", "/steps/{id=s1}/tapOn/selector/id", #""product.0""#),
      op("replace", "/steps/{id=s1}/tapOn/fallbacks/0", #"{ "text": "Mug" }"#),
      op("add", "/steps/{id=s3}/scrollUntilVisible/direction", #""up""#),
      waitStep)
    #expect(healed.changes == [.selector, .fallback, .scroll, .waitFor])
    #expect(healed.patch.operations.count == HealPatch.defaultMaxOperations)
  }

  // MARK: What it may not

  @Test func refusesAPatchThatChangesNothing() {
    #expect(violation() == .changesNothing)
    #expect(violation(op("test", "/steps/{id=s4}/locked", "true")) == .changesNothing)
  }

  @Test func refusesMoreOperationsThanTheLimit() {
    let check = op("test", "/name", #""Check out""#)
    #expect(
      violation(check, check, check, check, check, check) == .tooLarge(operations: 6, limit: 5))
    #expect(throws: HealPatch.Violation.tooLarge(operations: 2, limit: 1)) {
      try heal(waitStep, check, maxOperations: 1)
    }
  }

  @Test func refusesAPatchThatDoesNotApply() throws {
    let violation = try #require(violation(op("remove", "/steps/{id=s9}")))
    guard case .doesNotApply(let error) = violation else {
      Issue.record("Expected doesNotApply, got \(violation)")
      return
    }
    #expect(error.code == .flowInvalid)
    #expect(error.message.contains("s9"))
  }

  @Test(arguments: [
    (op("replace", "/intent", #""Buy anything""#), "intent"),
    (op("add", "/tags/-", #""smoke""#), "tags"),
    (op("add", "/env", #"["staging"]"#), "env"),
    (op("add", "/preconditions", #"{ "launchApp": { "clearState": true } }"#), "preconditions"),
  ])
  func refusesChangesToTheFlowItself(operation: String, field: String) {
    #expect(violation(operation) == .changesFlow(field))
  }

  @Test(arguments: [
    // An assertion's selector, its expectation, the assertion itself.
    (op("replace", "/steps/{id=s6}/assertVisible/selector/id", #""ok""#), "s6"),
    (op("replace", "/steps/{id=s7}/assertText/contains", #""Receipt""#), "s7"),
    (op("remove", "/steps/{id=s6}"), "s6"),
    (
      op("replace", "/steps/{id=s6}", step("s6", #""waitFor": { "selector": { "id": "ok" } }"#)),
      "s6"
    ),
    // A locked step's selector, its fallbacks, its lock, the step itself.
    (op("replace", "/steps/{id=s4}/tapOn/selector/id", #""pay""#), "s4"),
    (op("add", "/steps/{id=s4}/tapOn/fallbacks", #"[{ "text": "Pay" }]"#), "s4"),
    (op("remove", "/steps/{id=s4}/locked"), "s4"),
    (op("remove", "/steps/{id=s4}"), "s4"),
  ])
  func refusesChangesToLockedStepsAndAssertions(operation: String, step: String) {
    #expect(violation(operation) == .changesProtectedStep(Step.ID(rawValue: step)))
  }

  @Test func refusesRemovingAStep() {
    #expect(violation(op("remove", "/steps/{id=s3}")) == .removesStep("s3"))
  }

  @Test func refusesReorderingSteps() {
    let move = #"{ "op": "move", "from": "/steps/{id=s3}", "path": "/steps/{id=s2}" }"#
    #expect(violation(move) == .reordersSteps)
  }

  @Test(arguments: [
    (op("replace", "/steps/{id=s1}/intent", #""Open a product""#), "s1", "intent"),
    (op("add", "/steps/{id=s2}/optional", "true"), "s2", "optional"),
    (op("add", "/steps/{id=s2}/timeoutMs", "30000"), "s2", "timeoutMs"),
    (op("add", "/steps/{id=s1}/locked", "true"), "s1", "locked"),
    (op("add", "/steps/{id=s1}/note", #""Healed""#), "s1", "note"),
    (op("replace", "/steps/{id=s2}/inputText/text", #""FREE""#), "s2", "inputText"),
    (op("add", "/steps/{id=s2}/inputText/mode", #""append""#), "s2", "inputText"),
    (op("replace", "/steps/{id=s5}/waitFor/state", #""visible""#), "s5", "waitFor"),
    (op("replace", "/steps/{id=s1}", firstProductAsAWait), "s1", "tapOn"),
  ])
  func refusesChangesBeyondHowAStepIsDone(operation: String, step: String, field: String) {
    #expect(violation(operation) == .changesStep(Step.ID(rawValue: step), field))
  }

  @Test func refusesAddingALockedStep() {
    let locked = step("s8", #""locked": true, "tapOn": { "selector": { "id": "order.done" } }"#)
    #expect(violation(op("add", "/steps/-", locked)) == .addsLockedStep("s8"))
  }

  @Test func explainsAViolationToTheHealer() {
    #expect(HealPatch.Violation.changesProtectedStep("s6").description.contains("`s6`"))
    #expect(HealPatch.Violation.tooLarge(operations: 6, limit: 5).description.contains("journey"))
  }
}
