import CrampetDevice
import CrampetDriver
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

/// The `UIDriver` port (`XCUITestUIDriver`) against the fixture app on a real simulator: every
/// port method, the element actions and the driver's refusals.
///
///     CRAMPET_E2E=1 swift test --filter UIDriverE2ETests
///
/// `CRAMPET_E2E_DEVICE_ID` picks a simulator by UDID (default: an "iPhone 17"), e.g. one of its
/// own while another XCUITest session runs on the usual one.
// Serialized: each test runs its own driver, and one simulator runs one XCUITest session at a time.
@Suite(.serialized, .enabled(if: ProcessInfo.processInfo.environment["CRAMPET_E2E"] == "1"))
struct UIDriverE2ETests {
  static let repo = URL(filePath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
  static let output = repo.appending(path: ".build/e2e", directoryHint: .isDirectory)
  static let appID = "dev.crampet.fixtures.sampleapp"
  static let device =
    ProcessInfo.processInfo.environment["CRAMPET_E2E_DEVICE_ID"].map {
      DeviceSpec(id: DeviceID($0))
    }
    ?? DeviceSpec(name: "iPhone 17")

  /// `health`, `appState`, `pressButton` and `activate`: home sends the app to the background,
  /// activate brings it back.
  @Test(.timeLimit(.minutes(30)))
  func healthAndAppLifecycle() async throws {
    try await withFixture(arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"]) { driver in
      let health = try await driver.health()
      print("▸ \(health)")
      #expect(health.osVersion.hasPrefix("27"))
      #expect(!health.driverVersion.isEmpty && !health.deviceName.isEmpty)
      #expect(health.uptime > .zero)

      #expect(try await driver.appState(of: Self.appID) == .foreground)
      try await driver.pressButton(.home)
      #expect(try await driver.waitForState(.background, of: Self.appID))

      let back = await #expect(throws: CrampetError.self) { try await driver.pressButton(.back) }
      #expect(back?.code == .unsupported)

      #expect(try await driver.activate(Self.appID) == .foreground)
      let snapshot = try await driver.snapshot(of: Self.appID, generation: 1)
      #expect(snapshot.node(identifier: "home.greeting") != nil)
    }
  }

  /// Every `ElementAction` on an element, a point target, and the refusals that need no special
  /// screen (`TARGET_NOT_FOUND`, `TARGET_MOVED`).
  @Test(.timeLimit(.minutes(30)))
  func elementActions() async throws {
    try await withFixture(arguments: ["-crampetTestMode", "-crampetDisableAnimations"]) {
      driver in
      let signIn = try #require(Query(identifier: "welcome.signIn"))
      var outcome = try await driver.act(
        .tap, on: .element(signIn, expectedFrame: nil), in: Self.appID, timeout: .seconds(10))
      #expect(outcome.method == .element)
      #expect(outcome.matches == 1)

      let emailQuery = try #require(
        Query(nativeType: "textField", identifier: "signIn.email"))
      let email = Target.element(emailQuery, expectedFrame: nil)
      try await driver.act(.typeText("first@example.com", replace: false), on: email)
      #expect(try await driver.value(of: "signIn.email") == "first@example.com")
      try await driver.act(.typeText("ada@example.com", replace: true), on: email)
      #expect(try await driver.value(of: "signIn.email") == "ada@example.com")
      try await driver.act(.clear, on: email)
      let cleared = try await driver.value(of: "signIn.email")
      #expect(cleared == nil || cleared == "Email", "empty, or showing its placeholder")

      // Gestures with no effect to check beyond the outcome.
      outcome = try await driver.act(.doubleTap, on: email)
      #expect(outcome.method == .element)
      outcome = try await driver.act(.longPress(.milliseconds(600)), on: email)
      #expect(outcome.method == .element)

      // A point target: the password field's centre, taken just now (grade F selectors only).
      let password = try #require(
        try await driver.snapshot(of: Self.appID, generation: 2).node(identifier: "signIn.password")
      )
      outcome = try await driver.act(.tap, on: .point(password.frame.center))
      #expect(outcome.method == .point)
      let typeAtPoint = await #expect(throws: CrampetError.self) {
        try await driver.act(.typeText("secret", replace: false), on: .point(password.frame.center))
      }
      #expect(typeAtPoint?.code == .invalidArguments, "text needs an element target")

      let missing = try #require(Query(identifier: "signIn.missing"))
      let notFound = await #expect(throws: CrampetError.self) {
        try await driver.act(.tap, on: .element(missing, expectedFrame: nil), timeout: .zero)
      }
      #expect(notFound?.code == .targetNotFound)

      let elsewhere = Rect(x: 0, y: 700, width: 100, height: 40)
      let moved = await #expect(throws: CrampetError.self) {
        try await driver.act(.tap, on: .element(emailQuery, expectedFrame: elsewhere))
      }
      #expect(moved?.code == .targetMoved)
    }
  }

  /// `scrollIntoView`, a raw `swipe` that dismisses a sheet, and the refusals that need a
  /// particular screen: `TARGET_AMBIGUOUS` and `TARGET_NOT_HITTABLE` (a toast over "Done").
  @Test(.timeLimit(.minutes(30)))
  func scrollingSwipingAndRefusals() async throws {
    try await withFixture(arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"]) { driver in
      // Swipe the Details sheet down by its top edge.
      try await driver.act(.tap, on: .label("Show details", type: "button"))
      let sheet = try await driver.waitFor(identifier: "details.close")
      let screen = try await driver.snapshot(of: Self.appID, generation: 3).screen
      let x = screen.width / 2
      try await driver.swipe(
        from: Point(x: x, y: sheet.frame.y), to: Point(x: x, y: screen.height - 20),
        duration: .milliseconds(200))
      #expect(try await driver.waitUntilGone(identifier: "details.close"))

      // "Pay" is both the tab button and the screen's title.
      try await driver.act(.tap, on: .label("Pay", type: "button"))
      _ = try await driver.waitFor(identifier: "tab.pay")
      let ambiguous = await #expect(throws: CrampetError.self) {
        try await driver.act(.tap, on: .label("Pay"))
      }
      #expect(ambiguous?.code == .targetAmbiguous)

      // Row 27 isn't in the tree until scrolled near it.
      let row = Target.label("Single-use card", type: "button")
      let scrolled = try await driver.act(.scrollIntoView, on: row, timeout: .seconds(20))
      #expect(scrolled.method == .element)
      try await driver.act(.tap, on: row)
      try await driver.act(.tap, on: .label("Got it", type: "button"))
      let generate = try #require(Query(identifier: "suc.generate"))
      try await driver.act(.tap, on: .element(generate, expectedFrame: nil))

      // The toast covers "Done" for 3 s: a short timeout is refused, never a tap on the toast.
      _ = try await driver.waitFor(identifier: "toast.message")
      let done = try #require(Query(identifier: "suc.done"))
      let covered = await #expect(throws: CrampetError.self) {
        try await driver.act(
          .tap, on: .element(done, expectedFrame: nil), timeout: .milliseconds(300))
      }
      #expect(covered?.code == .targetNotHittable)
    }
  }

  /// `alert` and `handleAlert` on a system prompt: iOS's "Save Password?" sheet after signing in,
  /// which the system presents inside the app's tree. A fresh install makes iOS offer it.
  ///
  /// Not covered: SpringBoard alerts (the fixture's notifications request shows no prompt on the
  /// iOS 27 simulator: the request stays pending) and the app's own alerts (none in the fixture
  /// yet).
  @Test(.timeLimit(.minutes(30)))
  func systemAlert() async throws {
    try await withFixture(
      arguments: ["-crampetTestMode", "-crampetDisableAnimations"], reinstall: true
    ) { driver in
      #expect(try await driver.alert(in: Self.appID, timeout: .zero) == nil)

      try await driver.act(.tap, on: .label("Sign in", type: "button"), timeout: .seconds(10))
      let email = try #require(Query(identifier: "signIn.email"))
      let password = try #require(Query(identifier: "signIn.password"))
      try await driver.act(
        .typeText("ada@example.com", replace: true), on: .element(email, expectedFrame: nil))
      try await driver.act(
        .typeText("correct horse", replace: true), on: .element(password, expectedFrame: nil))
      try await driver.act(.tap, on: .label("Continue", type: "button"))

      let shown = try #require(try await driver.alert(in: Self.appID, timeout: .seconds(10)))
      print("▸ \(shown)")
      #expect(shown.buttons.contains("Not Now"))

      let noSuchButton = await #expect(throws: CrampetError.self) {
        try await driver.handleAlert(.tapButton("Later"), in: Self.appID, timeout: .seconds(2))
      }
      #expect(noSuchButton?.code == .targetNotFound)

      let dismissed = try await driver.handleAlert(.dismiss, in: Self.appID, timeout: .seconds(2))
      #expect(dismissed == shown)
      #expect(try await driver.alert(in: Self.appID, timeout: .milliseconds(500)) == nil)

      let none = await #expect(throws: CrampetError.self) {
        try await driver.handleAlert(.accept, in: Self.appID, timeout: .milliseconds(200))
      }
      #expect(none?.code == .alertNotFound)
    }
  }

  // MARK: - Helpers

  typealias Target = ElementTarget
  typealias Query = CrampetDevice.ElementQuery

  /// Boots the device, installs (with `reinstall`, first uninstalls) and launches the fixture app,
  /// starts the driver, waits for the app to be in the foreground, and runs `body`.
  func withFixture(
    arguments: [String], reinstall: Bool = false, test: String = #function,
    _ body: (XCUITestUIDriver) async throws -> Void
  ) async throws {
    let runner = ProcessRunner()
    let lifecycle = SimctlLifecycle(runner: runner)
    let device = try await lifecycle.boot(Self.device)
    let product = try await DriverBuild(
      sourceRoot: Self.repo, cacheRoot: Self.output.appending(path: "drivers"), runner: runner
    ).build()
    if reinstall { try? await lifecycle.uninstall(Self.appID, on: device) }
    try await lifecycle.install(try await fixtureApp(device: device, runner: runner), on: device)
    try await lifecycle.launch(Self.appID, on: device, arguments: arguments, environment: [:])

    let process = DriverProcess(
      xctestrun: product.xctestrun, device: device,
      log: Self.output.appending(path: "driver-\(test.prefix { $0 != "(" }).log"), runner: runner)
    let driver = XCUITestUIDriver(client: try await process.start())
    do {
      #expect(try await driver.waitForState(.foreground, of: Self.appID))
      try await body(driver)
    } catch {
      await process.stop()
      throw error
    }
    await process.stop()
  }

  /// An incremental `xcodebuild build` of the fixture app (quick when nothing changed).
  func fixtureApp(device: DeviceID, runner: ProcessRunner) async throws -> URL {
    let derivedData = Self.output.appending(path: "dd-fixture")
    _ = try await runner.run(
      .xcrun([
        "xcodebuild", "build", "-quiet",
        "-project", Self.repo.appending(path: "fixtures/sample-ios-app/SampleApp.xcodeproj").path,
        "-scheme", "SampleApp",
        "-destination", "id=\(device.rawValue)",
        "-derivedDataPath", derivedData.path,
      ]),
      timeout: .seconds(900))
    return derivedData.appending(path: "Build/Products/Debug-iphonesimulator/SampleApp.app")
  }
}

extension XCUITestUIDriver {
  @discardableResult
  fileprivate func act(
    _ action: ElementAction, on target: ElementTarget, timeout: Duration = .seconds(5)
  ) async throws -> ActionOutcome {
    try await act(action, on: target, in: UIDriverE2ETests.appID, timeout: timeout)
  }

  /// Polls `appState` for up to 10 s.
  fileprivate func waitForState(_ state: AppState, of appID: String) async throws -> Bool {
    let deadline = ContinuousClock.now + .seconds(10)
    while try await appState(of: appID) != state {
      guard ContinuousClock.now < deadline else { return false }
      try await Task.sleep(for: .milliseconds(100))
    }
    return true
  }

  /// The element with `identifier`, once a snapshot shows it (up to 10 s).
  fileprivate func waitFor(identifier: String) async throws -> ElementNode {
    let deadline = ContinuousClock.now + .seconds(10)
    while true {
      let snapshot = try await snapshot(of: UIDriverE2ETests.appID, generation: 0)
      if let node = snapshot.node(identifier: identifier) { return node }
      guard ContinuousClock.now < deadline else {
        throw CrampetError(code: .targetNotFound, message: "\(identifier) never showed")
      }
      try await Task.sleep(for: .milliseconds(100))
    }
  }

  /// Whether the element with `identifier` leaves the screen within 5 s.
  fileprivate func waitUntilGone(identifier: String) async throws -> Bool {
    let deadline = ContinuousClock.now + .seconds(5)
    while try await snapshot(of: UIDriverE2ETests.appID, generation: 0)
      .node(identifier: identifier) != nil
    {
      guard ContinuousClock.now < deadline else { return false }
      try await Task.sleep(for: .milliseconds(100))
    }
    return true
  }

  fileprivate func value(of identifier: String) async throws -> String? {
    try await snapshot(of: UIDriverE2ETests.appID, generation: 0).node(identifier: identifier)?
      .value
  }
}

extension ElementTarget {
  fileprivate static func label(_ label: String, type: String? = nil) -> ElementTarget {
    .element(UIDriverE2ETests.Query(nativeType: type, label: label)!, expectedFrame: nil)
  }
}

extension Snapshot {
  fileprivate func node(identifier: String) -> ElementNode? {
    root.preOrder.first { $0.identifier == identifier }
  }
}
