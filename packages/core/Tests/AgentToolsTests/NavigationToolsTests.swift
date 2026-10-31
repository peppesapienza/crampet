import CrampetAgentTools
import CrampetDevice
import CrampetDeviceTestSupport
import CrampetPrimitives
import Foundation
import MCP
import Synchronization
import Testing

/// The navigation tools over MCP, each on a `NavigationDriver` script.
struct NavigationToolsTests {
  private typealias Element = ScriptedDriver.Element

  private let list = [
    Element(.list, "Table", identifier: "items"),
    Element(.cell, "Cell", label: "Item 1"),
  ]
  private let done = [Element(.staticText, "StaticText", label: "Done")]

  /// Runs `body` against the tools of a session on `driver`.
  private func withTools(
    _ driver: NavigationDriver, relauncher: (any AppRelauncher)? = nil,
    _ body: (Client) async throws -> Void
  ) async throws {
    let tools = DeviceTools(
      session: DeviceSession(driver, settleTimeout: .milliseconds(300)),
      relauncher: relauncher)
    let server = AgentToolServer()
    defer { Task { await server.stop() } }
    let client = try await Client.connected(
      to: try await server.openSession(try tools.tools(), scope: tools.scope))
    _ = try await client.callTool(name: "observe", arguments: [:])
    try await body(client)
  }

  @Test func listsTheNavigationToolsAndRelaunchOnlyWithARelauncher() async throws {
    try await withTools(NavigationDriver(screens: [list])) { client in
      let listed = try await client.listTools().tools.map(\.name)
      #expect(!listed.contains("relaunch"))
    }
    try await withTools(NavigationDriver(screens: [list]), relauncher: FakeRelauncher()) {
      client in
      let listed = try await client.listTools().tools.map(\.name)
      #expect(listed.contains("relaunch"))
    }
  }

  @Test func screenshotReturnsAJPEG() async throws {
    let driver = NavigationDriver(screens: [list])
    try await withTools(driver) { client in
      let result = try await client.callTool(name: "screenshot", arguments: [:])
      #expect(result.isError != true)
      #expect(result.content.text.contains("200×400"))
      let images = result.content.images
      #expect(images.map(\.mimeType) == ["image/jpeg"])
      #expect(images.map(\.data) == [Data([0xFF, 0xD8, 0xFF, 0xD9]).base64EncodedString()])
      #expect(driver.calls.last == "screenshot 0.5")
    }
  }

  @Test func longPressActsByIdentityAndReturnsTheSettledScreen() async throws {
    let driver = NavigationDriver(screens: [list, done])
    try await withTools(driver) { client in
      let result = try await client.callTool(
        name: "long_press", arguments: ["ref": "e3", "duration_ms": 700])
      #expect(result.isError != true)
      #expect(result.content.text.hasPrefix("Long-pressed e3. The screen changed:"))
      #expect(result.content.text.contains(#""Done""#))
      #expect(driver.calls.first == #"longPress(0.7 seconds) type=Cell label="Item 1""#)

      let tooShort = try await client.callTool(
        name: "long_press", arguments: ["ref": "e3", "duration_ms": 10])
      #expect(tooShort.isError == true)
    }
  }

  @Test func scrollDragsThroughTheScrollViewAndSwipeThroughTheScreen() async throws {
    let feed = ElementNode(
      ref: ElementRef(2), role: .scrollView, nativeType: "ScrollView", identifier: "feed",
      frame: Rect(x: 0, y: 100, width: 400, height: 300), traits: [.enabled, .scrollable])
    let moved = ElementNode(
      ref: ElementRef(2), role: .staticText, nativeType: "StaticText", label: "Done",
      frame: Rect(x: 0, y: 0, width: 100, height: 40))
    let driver = NavigationDriver(trees: [[feed], [moved], [feed], [moved]])
    try await withTools(driver) { client in
      let scrolled = try await client.callTool(name: "scroll", arguments: ["direction": "down"])
      #expect(scrolled.content.text.hasPrefix("Scrolled down. The screen changed:"))
      _ = try await client.callTool(name: "observe", arguments: [:])
      let swiped = try await client.callTool(name: "swipe", arguments: ["direction": "down"])
      #expect(swiped.content.text.hasPrefix("Swiped down."))

      let (scroll, swipe) = (driver.swipes[0], driver.swipes[1])
      #expect(scroll.start == Point(x: 200, y: 310) && scroll.end == Point(x: 200, y: 190))
      #expect(swipe.start == Point(x: 200, y: 240) && swipe.end == Point(x: 200, y: 560))
    }
  }

  @Test func swipeStaysInsideTheNamedElement() async throws {
    let row = Element(
      .cell, "Cell", label: "Row", frame: Rect(x: 0, y: 200, width: 400, height: 80))
    let driver = NavigationDriver(screens: [[row], done])
    try await withTools(driver) { client in
      let result = try await client.callTool(
        name: "swipe", arguments: ["direction": "left", "ref": "e2"])
      #expect(result.isError != true)
      let swipe = try #require(driver.swipes.first)
      #expect(swipe.end.x < swipe.start.x)
      #expect((200...280).contains(swipe.start.y) && swipe.start.y == swipe.end.y)

      let stale = try await client.callTool(
        name: "scroll", arguments: ["direction": "up", "ref": "e99"])
      #expect(stale.isError == true)
    }
  }

  @Test func backTapsTheNavigationBarsBackButton() async throws {
    let bar = ElementNode(
      ref: ElementRef(3), role: .navigationBar, nativeType: "NavigationBar", identifier: "Detail",
      frame: Rect(x: 0, y: 50, width: 400, height: 44),
      children: [
        ElementNode(
          ref: ElementRef(4), role: .button, nativeType: "Button", identifier: "BackButton",
          label: "Home", frame: Rect(x: 8, y: 50, width: 80, height: 44),
          traits: [.enabled, .goesBack])
      ])
    let home = ElementNode(
      ref: ElementRef(2), role: .staticText, nativeType: "StaticText", label: "Home",
      frame: Rect(x: 0, y: 0, width: 100, height: 40))
    let driver = NavigationDriver(trees: [[bar], [home]])
    try await withTools(driver) { client in
      let result = try await client.callTool(name: "back", arguments: [:])
      #expect(result.isError != true)
      #expect(result.content.text.hasPrefix("Went back. The screen changed:"))
      #expect(driver.calls.first?.hasPrefix("tap ") == true)
      #expect(driver.calls.first?.contains(#"identifier="BackButton""#) == true)
    }
  }

  @Test func backIgnoresTheNavigationBarsOtherButtons() async throws {
    let bar = ElementNode(
      ref: ElementRef(3), role: .navigationBar, nativeType: "NavigationBar", identifier: "Detail",
      frame: Rect(x: 0, y: 50, width: 400, height: 44),
      children: [
        ElementNode(
          ref: ElementRef(4), role: .button, nativeType: "Button", identifier: "Cancel",
          label: "Cancel", frame: Rect(x: 8, y: 50, width: 80, height: 44))
      ])
    let driver = NavigationDriver(trees: [[bar]])
    try await withTools(driver) { client in
      let result = try await client.callTool(name: "back", arguments: [:])
      #expect(result.isError == true)
      #expect(driver.calls.isEmpty, "Cancel wasn't tapped")
    }
  }

  @Test func backWithoutAButtonIsAnErrorOnIOSAndPressesBackOnAndroid() async throws {
    try await withTools(NavigationDriver(screens: [list])) { client in
      let result = try await client.callTool(name: "back", arguments: [:])
      #expect(result.isError == true)
      #expect(result.content.text.contains("no back button"))
    }
    let android = NavigationDriver(screens: [list, done], hasHardwareBack: true)
    try await withTools(android) { client in
      let result = try await client.callTool(name: "back", arguments: [:])
      #expect(result.isError != true)
      #expect(android.calls == ["press back"])
    }
  }

  @Test func handleAlertAnswersWithTheActionOrAButton() async throws {
    let driver = NavigationDriver(screens: [list, done, list])
    try await withTools(driver) { client in
      let accepted = try await client.callTool(
        name: "handle_alert", arguments: ["action": "accept"])
      #expect(accepted.content.text.hasPrefix("Answered the alert (accept). The screen changed:"))

      let tapped = try await client.callTool(
        name: "handle_alert", arguments: ["action": "tap_button", "label": "Allow"])
      #expect(tapped.isError != true)
      #expect(driver.calls == ["alert accept", #"alert tapButton("Allow")"#])

      let unlabelled = try await client.callTool(
        name: "handle_alert", arguments: ["action": "tap_button"])
      #expect(unlabelled.isError == true)
      #expect(unlabelled.content.text.contains("needs a `label`"))
      #expect(driver.calls.count == 2, "nothing reached the device")
    }
  }

  @Test func waitForReturnsWhenTheTextAppearsAndSaysWhenItTimesOut() async throws {
    let driver = NavigationDriver(screens: [list, list, done], advancingOnSnapshot: true)
    try await withTools(driver) { client in
      let appeared = try await client.callTool(
        name: "wait_for", arguments: ["text": "Done", "timeout_ms": 5000])
      #expect(appeared.isError != true)
      #expect(appeared.content.text.hasPrefix(#""Done" is visible. The screen is:"#))

      let missing = try await client.callTool(
        name: "wait_for", arguments: ["text": "Nope", "timeout_ms": 50])
      #expect(missing.isError != true)
      #expect(
        missing.content.text.hasPrefix(#"Timed out after 50 ms: "Nope" is still not visible."#))
    }
  }

  @Test func waitForGoneAndForARef() async throws {
    let driver = NavigationDriver(screens: [list, list, done], advancingOnSnapshot: true)
    try await withTools(driver) { client in
      let gone = try await client.callTool(
        name: "wait_for", arguments: ["text": "Item 1", "state": "gone", "timeout_ms": 5000])
      #expect(gone.content.text.hasPrefix(#""Item 1" is gone."#))
    }
    let refDriver = NavigationDriver(screens: [list, done], advancingOnSnapshot: true)
    try await withTools(refDriver) { client in
      let gone = try await client.callTool(
        name: "wait_for", arguments: ["ref": "e3", "state": "gone", "timeout_ms": 5000])
      #expect(gone.content.text.hasPrefix("e3 is gone."))
    }
  }

  @Test func waitForARefOutsideTheScreenIsNotVisible() async throws {
    let below = ElementNode(
      ref: ElementRef(2), role: .button, nativeType: "Button", label: "Far",
      frame: Rect(x: 0, y: 900, width: 100, height: 40))
    try await withTools(NavigationDriver(trees: [[below]])) { client in
      let result = try await client.callTool(
        name: "wait_for", arguments: ["ref": "e2", "timeout_ms": 50])
      #expect(result.content.text.hasPrefix("Timed out after 50 ms: e2 is still not visible."))
      let text = try await client.callTool(
        name: "wait_for", arguments: ["text": "Far", "timeout_ms": 50])
      #expect(text.content.text.hasPrefix("Timed out after 50 ms"))
    }
  }

  @Test func waitForNeedsExactlyOneOfTextAndRef() async throws {
    try await withTools(NavigationDriver(screens: [list])) { client in
      for arguments: [String: Value] in [[:], ["text": "a", "ref": "e2"]] {
        let result = try await client.callTool(name: "wait_for", arguments: arguments)
        #expect(result.isError == true)
        #expect(result.content.text.contains("exactly one of `text` and `ref`"))
      }
      let outOfRange = try await client.callTool(
        name: "wait_for", arguments: ["text": "a", "timeout_ms": 60_000])
      #expect(outOfRange.isError == true)
    }
  }

  @Test func relaunchRestartsTheAppAndReturnsItsFirstScreen() async throws {
    let relauncher = FakeRelauncher()
    try await withTools(NavigationDriver(screens: [list]), relauncher: relauncher) { client in
      let result = try await client.callTool(
        name: "relaunch", arguments: ["clear_state": true])
      #expect(result.isError != true)
      #expect(result.content.text.hasPrefix("Relaunched with a clean state. The screen is:"))
      #expect(result.content.text.contains(#""Item 1""#))
      _ = try await client.callTool(name: "relaunch", arguments: [:])
      #expect(relauncher.requests == [true, false])
    }
  }
}

private final class FakeRelauncher: AppRelauncher {
  private let recorded = Mutex<[Bool]>([])
  var requests: [Bool] { recorded.withLock { $0 } }

  func relaunch(clearState: Bool) async throws {
    recorded.withLock { $0.append(clearState) }
  }
}
