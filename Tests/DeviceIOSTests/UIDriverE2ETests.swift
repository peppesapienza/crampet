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
/// `CRAMPET_E2E_DEVICE_ID` picks the simulator (see `E2E`).
extension E2E {
  @Suite
  struct UIDriverE2ETests {
    /// `health`, `appState`, `pressButton` and `activate`: home sends the app to the background,
    /// activate brings it back.
    @Test(.timeLimit(.minutes(30)))
    func healthAndAppLifecycle() async throws {
      try await withFixture(arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"]) {
        driver in
        let health = try await driver.health()
        print("▸ \(health)")
        #expect(health.osVersion.hasPrefix("27"))
        #expect(!health.driverVersion.isEmpty && !health.deviceName.isEmpty)
        #expect(health.uptime > .zero)

        #expect(try await driver.appState(of: E2E.appID) == .foreground)
        try await driver.pressButton(.home)
        #expect(try await driver.waitForState(.background, of: E2E.appID))

        let back = await #expect(throws: CrampetError.self) { try await driver.pressButton(.back) }
        #expect(back?.code == .unsupported)

        #expect(try await driver.activate(E2E.appID) == .foreground)
        let snapshot = try await driver.snapshot(of: E2E.appID, generation: 1)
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
          .tap, on: .element(signIn, expectedFrame: nil), in: E2E.appID, timeout: .seconds(10))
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
          try await driver.snapshot(of: E2E.appID, generation: 2).node(
            identifier: "signIn.password")
        )
        outcome = try await driver.act(.tap, on: .point(password.frame.center))
        #expect(outcome.method == .point)
        let typeAtPoint = await #expect(throws: CrampetError.self) {
          try await driver.act(
            .typeText("secret", replace: false), on: .point(password.frame.center))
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
      try await withFixture(arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"]) {
        driver in
        // Swipe the Details sheet down by its top edge.
        try await driver.act(.tap, on: .label("Show details", type: "button"))
        let sheet = try await driver.waitFor(identifier: "details.close")
        let screen = try await driver.snapshot(of: E2E.appID, generation: 3).screen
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
    /// SpringBoard alerts: `springBoardAlert`; the app's own alerts: `DeviceIOSE2ETests`.
    @Test(.timeLimit(.minutes(30)))
    func systemAlert() async throws {
      try await withFixture(
        arguments: ["-crampetTestMode", "-crampetDisableAnimations"], reinstall: true
      ) { driver in
        #expect(try await driver.alert(in: E2E.appID, timeout: .zero) == nil)

        try await driver.act(.tap, on: .label("Sign in", type: "button"), timeout: .seconds(10))
        let email = try #require(Query(identifier: "signIn.email"))
        let password = try #require(Query(identifier: "signIn.password"))
        try await driver.act(
          .typeText("ada@example.com", replace: true), on: .element(email, expectedFrame: nil))
        try await driver.act(
          .typeText("correct horse", replace: true), on: .element(password, expectedFrame: nil))
        try await driver.act(.tap, on: .label("Continue", type: "button"))

        let shown = try #require(try await driver.alert(in: E2E.appID, timeout: .seconds(10)))
        print("▸ \(shown)")
        #expect(shown.buttons.contains("Not Now"))

        let noSuchButton = await #expect(throws: CrampetError.self) {
          try await driver.handleAlert(.tapButton("Later"), in: E2E.appID, timeout: .seconds(2))
        }
        #expect(noSuchButton?.code == .targetNotFound)

        let dismissed = try await driver.handleAlert(.dismiss, in: E2E.appID, timeout: .seconds(2))
        #expect(dismissed == shown)
        #expect(try await driver.alert(in: E2E.appID, timeout: .milliseconds(500)) == nil)

        let none = await #expect(throws: CrampetError.self) {
          try await driver.handleAlert(.accept, in: E2E.appID, timeout: .milliseconds(200))
        }
        #expect(none?.code == .alertNotFound)
      }
    }

    /// A SpringBoard alert: the location permission prompt (the notifications one stays pending on
    /// the iOS 27 simulator). It's a system surface in the snapshot, `alert` reads it, and
    /// `dismiss` picks "Don't Allow". A fresh install makes the status "not determined" again.
    @Test(.timeLimit(.minutes(30)))
    func springBoardAlert() async throws {
      try await withFixture(
        arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"], reinstall: true
      ) { driver in
        try await driver.act(.tap, on: .label("Settings", type: "button"))
        let status = try await driver.waitFor(identifier: "settings.locationStatus")
        #expect(status.label == "Location: not asked")

        let request = try #require(Query(identifier: "settings.location"))
        try await driver.act(.tap, on: .element(request, expectedFrame: nil))
        let shown = try #require(try await driver.alert(in: E2E.appID, timeout: .seconds(10)))
        print("▸ \(shown)")
        #expect(shown.buttons.contains { $0.hasPrefix("Allow") })
        #expect(shown.buttons.contains { $0 == "Don’t Allow" || $0 == "Don't Allow" })
        #expect(!(try await driver.snapshot(of: E2E.appID, generation: 4)).system.isEmpty)

        let dismissed = try await driver.handleAlert(.dismiss, in: E2E.appID, timeout: .seconds(2))
        #expect(dismissed == shown)
        #expect(try await driver.alert(in: E2E.appID, timeout: .milliseconds(500)) == nil)
        let deadline = ContinuousClock.now + .seconds(5)
        while try await driver.waitFor(identifier: "settings.locationStatus").label
          != "Location: denied"
        {
          guard ContinuousClock.now < deadline else {
            Issue.record("The app never saw the denial")
            break
          }
          try await Task.sleep(for: .milliseconds(100))
        }
      }
    }

    /// `DeviceSession.waitUntil` and `scroll` on the fixture's long Pay list: scroll down until
    /// the single-use card row is on screen, then to the end (the content stops moving), then
    /// back up.
    @Test(.timeLimit(.minutes(30)))
    func sessionWaitsAndScrolls() async throws {
      try await withFixture(arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"]) {
        driver in
        let session = DeviceSession(appID: E2E.appID, driver: driver)
        try await driver.act(.tap, on: .label("Pay", type: "button"))
        let pay = try await session.waitUntil(timeout: .seconds(10)) {
          $0.onScreen(label: "Transfer")
        }
        #expect(pay.held)
        #expect(!pay.snapshot.onScreen(label: "Single-use card"))

        let clock = ContinuousClock()
        var scrolls = 0
        var screen = pay.snapshot
        while !screen.onScreen(label: "Single-use card"), scrolls < 10 {
          let start = clock.now
          let report = try await session.scroll(.down)
          scrolls += 1
          print("▸ Scroll \(scrolls): changed=\(report.changed) in \(clock.now - start)")
          #expect(report.changed)
          screen = report.snapshot
        }
        #expect(screen.onScreen(label: "Single-use card"), "Not reached in \(scrolls) scrolls")

        var atEnd = false
        for _ in 0..<5 where !atEnd {
          atEnd = try await !session.scroll(.down).changed
        }
        #expect(atEnd, "The list never stopped moving")
        #expect(try await session.observe().onScreen(label: "Limits"))

        let up = try await session.scroll(.up)
        #expect(up.changed)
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
      let device = try await lifecycle.boot(E2E.device)
      let product = try await DriverBuild(
        sourceRoot: E2E.repo, cacheRoot: E2E.output.appending(path: "drivers"), runner: runner
      ).build()
      if reinstall { try? await lifecycle.uninstall(E2E.appID, on: device) }
      try await lifecycle.install(try await fixtureApp(device: device, runner: runner), on: device)
      try await lifecycle.launch(E2E.appID, on: device, arguments: arguments, environment: [:])

      let process = DriverProcess(
        xctestrun: product.xctestrun, device: device,
        log: E2E.output.appending(path: "driver-\(test.prefix { $0 != "(" }).log"), runner: runner)
      let driver = XCUITestUIDriver(client: try await process.start())
      do {
        #expect(try await driver.waitForState(.foreground, of: E2E.appID))
        try await body(driver)
      } catch {
        await process.stop()
        throw error
      }
      await process.stop()
    }

    /// An incremental `xcodebuild build` of the fixture app (quick when nothing changed).
    func fixtureApp(device: DeviceID, runner: ProcessRunner) async throws -> URL {
      let derivedData = E2E.output.appending(path: "dd-fixture")
      _ = try await runner.run(
        .xcrun([
          "xcodebuild", "build", "-quiet",
          "-project", E2E.repo.appending(path: "fixtures/sample-ios-app/SampleApp.xcodeproj").path,
          "-scheme", "SampleApp",
          "-destination", "id=\(device.rawValue)",
          "-derivedDataPath", derivedData.path,
        ]),
        timeout: .seconds(900))
      return derivedData.appending(path: "Build/Products/Debug-iphonesimulator/SampleApp.app")
    }
  }
}

extension XCUITestUIDriver {
  @discardableResult
  fileprivate func act(
    _ action: ElementAction, on target: ElementTarget, timeout: Duration = .seconds(5)
  ) async throws -> ActionOutcome {
    try await act(action, on: target, in: E2E.appID, timeout: timeout)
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
      let snapshot = try await snapshot(of: E2E.appID, generation: 0)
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
    while try await snapshot(of: E2E.appID, generation: 0)
      .node(identifier: identifier) != nil
    {
      guard ContinuousClock.now < deadline else { return false }
      try await Task.sleep(for: .milliseconds(100))
    }
    return true
  }

  fileprivate func value(of identifier: String) async throws -> String? {
    try await snapshot(of: E2E.appID, generation: 0).node(identifier: identifier)?
      .value
  }
}

extension ElementTarget {
  fileprivate static func label(_ label: String, type: String? = nil) -> ElementTarget {
    .element(E2E.UIDriverE2ETests.Query(nativeType: type, label: label)!, expectedFrame: nil)
  }
}

extension Snapshot {
  fileprivate func node(identifier: String) -> ElementNode? {
    root.preOrder.first { $0.identifier == identifier }
  }

  /// Whether an element labelled or showing `label` is entirely on screen.
  fileprivate func onScreen(label: String) -> Bool {
    let screen = Rect(size: screen)
    return root.preOrder.contains {
      ($0.label == label || $0.text == label) && $0.frame.intersection(screen) == $0.frame
    }
  }
}
