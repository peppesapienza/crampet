import CrampetDevice
import CrampetDeviceTestSupport
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetAgentTools

/// The `InteractionTrace` the device tools record (#27): each call that acts or waits, its element
/// on the screen before it, and how it ended, redacted (boundary 7).
struct TraceRecordingTests {
  private typealias Element = ScriptedDriver.Element

  private let list = [
    Element(.list, "Table", identifier: "items"),
    Element(.cell, "Cell", label: "Item 1"),
  ]
  private let done = [Element(.staticText, "StaticText", label: "Done")]

  /// A detail screen that stays put: a back button and a feed with one row.
  private let detail: [ElementNode] = [
    ElementNode(
      ref: ElementRef(2), role: .navigationBar, nativeType: "NavigationBar", identifier: "Detail",
      frame: Rect(x: 0, y: 50, width: 400, height: 44),
      children: [
        ElementNode(
          ref: ElementRef(3), role: .button, nativeType: "Button", identifier: "BackButton",
          label: "Home", frame: Rect(x: 8, y: 50, width: 80, height: 44),
          traits: [.enabled, .goesBack])
      ]),
    ElementNode(
      ref: ElementRef(4), role: .scrollView, nativeType: "ScrollView", identifier: "feed",
      frame: Rect(x: 0, y: 100, width: 400, height: 300), traits: [.enabled, .scrollable],
      children: [
        ElementNode(
          ref: ElementRef(5), role: .cell, nativeType: "Cell", label: "Item 1",
          frame: Rect(x: 0, y: 120, width: 400, height: 44))
      ]),
  ]

  @Test func recordsATapOnTheScreenItStartedFrom() async throws {
    let traced = TracedTools(NavigationDriver(screens: [list, done]))
    let before = try await traced.screen()
    let item = try before.ref("Item 1")

    try await traced.call("tap", #"{"ref":"\#(item)"}"#)

    let action = try #require(traced.actions.only)
    #expect(action.kind == .tap)
    #expect(action.outcome == .changed)
    #expect(action.target?.screen == before)
    #expect(action.target?.fingerprint.label == "Item 1")
    #expect(try await traced.screen() != before)
  }

  @Test func recordsEveryToolThatActsOrWaits() async throws {
    let relauncher = FakeAppRelauncher()
    let traced = TracedTools(NavigationDriver(trees: [detail]), relauncher: relauncher)
    let screen = try await traced.screen()
    let (item, feed) = (try screen.ref("Item 1"), try screen.ref("feed"))

    for (tool, arguments) in [
      ("observe", ""), ("screenshot", ""),
      ("tap", #"{"ref":"\#(item)"}"#), ("long_press", #"{"ref":"\#(item)"}"#),
      ("scroll", #"{"direction":"down","ref":"\#(feed)"}"#), ("swipe", #"{"direction":"left"}"#),
      ("back", ""), ("hide_keyboard", ""),
      ("handle_alert", #"{"action":"tap_button","label":"Allow"}"#),
      ("wait_for", #"{"text":"Item 1","timeout_ms":1000}"#),
      ("wait_for", #"{"text":"Nope","timeout_ms":50}"#),
      ("relaunch", #"{"clear_state":true}"#),
    ] {
      let output = try await traced.call(tool, arguments)
      #expect(!output.isError, "\(tool): \(output.text)")
    }

    let actions = traced.actions
    #expect(
      actions.map(\.kind.tool) == [
        "tap", "long_press", "scroll", "swipe", "back", "hide_keyboard", "handle_alert", "wait_for",
        "wait_for", "relaunch",
      ])
    #expect(
      actions.map { $0.target?.fingerprint.label ?? $0.target?.fingerprint.identifier } == [
        "Item 1", "Item 1", "feed", nil, "Home", nil, nil, "Item 1", nil, nil,
      ])
    #expect(actions[2].kind == .scroll(direction: .down))
    #expect(actions[3].kind == .swipe(direction: .left))
    #expect(actions[6].kind == .handleAlert(response: .tap(button: "Allow")))
    #expect(actions[9].kind == .relaunch(clearState: true))
    #expect(actions[7].outcome == .unchanged)
    #expect(actions[8].outcome == .timedOut)
    #expect(actions[9].outcome == .changed)
    guard case .waitFor(.visible, "Nope", let waited) = actions[8].kind else {
      Issue.record("Not the wait for Nope: \(actions[8].kind)")
      return
    }
    #expect(waited >= .milliseconds(50))
    #expect(relauncher.requests == [true])
  }

  @Test func recordsRefusalsOnAnElementAsFailedAndStaleRefsNotAtAll() async throws {
    let failing = TracedTools(NavigationDriver(screens: [list, list], failingFirstAction: true))
    let item = try await failing.screen().ref("Item 1")
    try await failing.call("tap", #"{"ref":"\#(item)"}"#)
    try await failing.call("tap", #"{"ref":"e99"}"#)
    try await failing.call("long_press", #"{"ref":"\#(item)","duration_ms":1}"#)

    let refused = try #require(failing.actions.only)
    guard case .failed(let message) = refused.outcome else {
      Issue.record("Not a failure: \(refused.outcome)")
      return
    }
    #expect(message.hasPrefix("TARGET_NOT_FOUND"))
    #expect(refused.target?.fingerprint.label == "Item 1")

    let dangerous = TracedTools(
      NavigationDriver(screens: [list]), dangerousLabels: DangerousLabels(["Item 1"]))
    let row = try await dangerous.screen().ref("Item 1")
    try await dangerous.call("tap", #"{"ref":"\#(row)"}"#)
    let unconfirmed = try #require(dangerous.actions.only)
    guard case .failed(let reason) = unconfirmed.outcome else {
      Issue.record("Not a failure: \(unconfirmed.outcome)")
      return
    }
    #expect(reason.hasPrefix("CONFIRMATION_REQUIRED"))
  }

  @Test func redactsWhatFillSecretTypedEverywhereInTheTrace() async throws {
    let value = FillSecretTests.value
    let traced = TracedTools(
      FillSecretTests.EchoDriver(), secrets: FillSecretTests.Secrets())
    let screen = try await traced.screen()
    let (field, submit) = (try screen.ref("signIn.password"), try screen.ref("Sign in"))

    try await traced.call("fill_secret", #"{"ref":"\#(field)","name":"PASSWORD"}"#)
    try await traced.call("tap", #"{"ref":"\#(submit)"}"#)
    try await traced.call("fill", #"{"ref":"\#(field)","text":"\#(value)"}"#)

    let actions = traced.actions
    #expect(actions.map(\.kind.tool) == ["fill_secret", "tap", "fill"])
    #expect(actions[0].kind == .fillSecret(name: "PASSWORD"))
    // The field showed the secret when the tap was picked.
    let shown = actions[1].target?.screen.root.first { $0.identifier == "signIn.password" }
    #expect(shown?.label == "${secrets.PASSWORD}")
    #expect(actions[2].kind == .fill(text: "${secrets.PASSWORD}"))
    let json = String(decoding: try JSONEncoder().encode(traced.recorder.trace), as: UTF8.self)
    #expect(!json.contains(value))
  }

  @Test func redactsAFailureThatQuotesTheSecret() async throws {
    let traced = TracedTools(
      FillSecretTests.EchoDriver(failing: true), secrets: FillSecretTests.Secrets())
    let field = try await traced.screen().ref("signIn.password")
    try await traced.call("fill_secret", #"{"ref":"\#(field)","name":"PASSWORD"}"#)

    let failed = try #require(traced.actions.only)
    guard case .failed(let message) = failed.outcome else {
      Issue.record("Not a failure: \(failed.outcome)")
      return
    }
    #expect(message.contains(#"No field to type "${secrets.PASSWORD}" into"#))
    #expect(!message.contains(FillSecretTests.value))
  }

  @Test func restartingForgetsWhatWasRecorded() async throws {
    let traced = TracedTools(NavigationDriver(screens: [list, done]))
    let item = try await traced.screen().ref("Item 1")
    try await traced.call("tap", #"{"ref":"\#(item)"}"#)
    traced.recorder.restart()
    traced.recorder.record(user: "Tap the second item")

    let entries = traced.recorder.trace.entries
    guard entries.count == 1, case .user(_, "Tap the second item") = entries[0] else {
      Issue.record("Not just the user's feedback: \(entries)")
      return
    }
  }

  @Test func thePictureAfterAnActionIsOfTheScreenItLeft() async throws {
    let traced = TracedTools(NavigationDriver(trees: [detail]))
    let feed = try await traced.screen().ref("feed")
    try await traced.call("scroll", #"{"ref":"\#(feed)","direction":"down"}"#)
    let entry = traced.recorder.trace.entries.count - 1
    #expect(await traced.tools.screenshot(scale: 0.5, afterEntry: entry) != nil)
    // Only the latest action's screen is kept.
    #expect(await traced.tools.screenshot(scale: 0.5, afterEntry: entry - 1) == nil)
  }

  @Test func noPictureOnceAnotherCallMovedTheDeviceOn() async throws {
    let traced = TracedTools(NavigationDriver(trees: [detail]))
    let feed = try await traced.screen().ref("feed")
    try await traced.call("scroll", #"{"ref":"\#(feed)","direction":"down"}"#)
    let entry = traced.recorder.trace.entries.count - 1
    // The next call reaches the device before the picture is taken.
    try await traced.call("observe")
    #expect(await traced.tools.screenshot(scale: 0.5, afterEntry: entry) == nil)
  }

  @Test func noPictureWhileASecretIsOnScreen() async throws {
    let traced = TracedTools(
      FillSecretTests.EchoDriver(), secrets: FillSecretTests.Secrets())
    let field = try await traced.screen().ref("signIn.password")
    try await traced.call("fill_secret", #"{"ref":"\#(field)","name":"PASSWORD"}"#)
    let entry = traced.recorder.trace.entries.count - 1
    #expect(await traced.tools.screenshot(scale: 0.5, afterEntry: entry) == nil)
  }

  @Test func recordsNothingWithoutARecorder() async throws {
    let tools = DeviceTools(session: DeviceSession(NavigationDriver(screens: [list, done])))
    #expect(try !tools.tools().map(\.name).contains("mark_step"))
    #expect(tools.recorder == nil)
  }
}

extension Array {
  /// The one element, or `nil` when there isn't exactly one.
  var only: Element? { count == 1 ? first : nil }
}
