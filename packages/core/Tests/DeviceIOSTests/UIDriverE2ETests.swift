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

    /// `typeText` types into its target only (#88): straight from one field into the next, the
    /// secure one included, and `NOT_FOCUSED` for a target that can't take focus while another
    /// field has it. The snapshot marks the field being typed into, and only it, `focused` (#130).
    @Test(.timeLimit(.minutes(30)))
    func typingGoesIntoTheTarget() async throws {
      try await withFixture(arguments: ["-crampetDisableAnimations"]) { driver in
        try await driver.act(.tap, on: .label("Sign in", type: "button"), timeout: .seconds(10))
        let email = Target.element(
          try #require(Query(identifier: "signIn.email")), expectedFrame: nil)
        let password = Target.element(
          try #require(Query(identifier: "signIn.password")), expectedFrame: nil)

        try await driver.act(.typeText("first@example.com", replace: false), on: email)
        #expect(try await driver.focusedIdentifiers() == ["signIn.email"])
        // Continue stays disabled while the password is empty.
        let notFocused = await #expect(throws: CrampetError.self) {
          try await driver.act(
            .typeText("stray", replace: false), on: .label("Continue", type: "button"),
            timeout: .seconds(1))
        }
        #expect(notFocused?.code == .notFocused)
        #expect(try await driver.value(of: "signIn.email") == "first@example.com")

        for round in 1...3 {
          let address = "user\(round)@example.com"
          let secret = String(repeating: "s", count: 8 + round)
          try await driver.act(.typeText(address, replace: true), on: email)
          try await driver.act(.typeText(secret, replace: true), on: password)
          #expect(try await driver.value(of: "signIn.email") == address, "round \(round)")
          // A secure field shows one bullet per character.
          #expect(
            try await driver.value(of: "signIn.password")?.count == secret.count, "round \(round)")
          #expect(try await driver.focusedIdentifiers() == ["signIn.password"], "round \(round)")
        }
      }
    }

    /// `scrollIntoView`, a raw `swipe` that dismisses a sheet, and the refusals that need a
    /// particular screen: `TARGET_AMBIGUOUS` and `TARGET_NOT_HITTABLE` (a toast over "Done").
    @Test(.timeLimit(.minutes(30)))
    func scrollingSwipingAndRefusals() async throws {
      try await withFixture(arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"]) {
        driver in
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

    /// An index among identical matches: the driver counts and locates the target in the app's
    /// snapshot but taps through `XCUIElementQuery.element(boundBy:)`, so index N must be the
    /// element the host's snapshot numbers N (`Snapshot.query(for:)`).
    @Test(.timeLimit(.minutes(30)))
    func tapByIndexAmongIdenticalMatches() async throws {
      try await withFixture(arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"]) {
        driver in
        let snapshot = try await driver.snapshot(of: E2E.appID, generation: 1)
        let buttons = snapshot.root.preOrder.filter {
          $0.nativeType == "button" && $0.label == "Pick"
        }
        try #require(buttons.count == 2, "The fixture's Home screen has two \"Pick\" buttons")
        // The host numbers them in tree order, which is also top to bottom here.
        #expect(buttons[0].frame.y < buttons[1].frame.y)
        let queries = try buttons.map { try #require(snapshot.query(for: $0)) }
        let pick = Query(nativeType: "button", label: "Pick")!
        #expect(queries == [pick.index(0), pick.index(1)])

        let ambiguous = await #expect(throws: CrampetError.self) {
          try await driver.act(.tap, on: .element(pick, expectedFrame: nil))
        }
        #expect(ambiguous?.code == .targetAmbiguous)

        // Each index lands on its own button, whichever was tapped before it.
        for (index, expected) in [(1, "second"), (0, "first"), (1, "second")] {
          let outcome = try await driver.act(
            .tap, on: .element(queries[index], expectedFrame: nil))
          #expect(outcome.matches == 2)
          let shown = try await poll(within: .seconds(5)) {
            let picked = try await driver.snapshot(of: E2E.appID, generation: 2)
              .node(identifier: "home.picked")
            return picked?.label == expected ? expected : nil
          }
          #expect(shown == expected, "Index \(index) should have picked \"\(expected)\"")
        }

        let outOfRange = await #expect(throws: CrampetError.self) {
          try await driver.act(.tap, on: .element(pick.index(2), expectedFrame: nil))
        }
        #expect(outOfRange?.code == .targetNotFound)
      }
    }

    /// A row whose centre is under the tab bar (#126, D63): the tap scrolls it clear and opens it,
    /// rather than landing on the "Pay" tab over it, which would scroll the list back to the top.
    @Test(.timeLimit(.minutes(30)))
    func tapScrollsATargetClearOfTheTabBar() async throws {
      try await withFixture(arguments: ["-crampetSkipLogin", "-crampetDisableAnimations"]) {
        driver in
        try await driver.act(.tap, on: .label("Pay", type: "button"))
        _ = try await driver.waitFor(identifier: "tab.pay")

        let row = Target.label("Single-use card", type: "button")
        try await driver.act(.scrollIntoView, on: row, timeout: .seconds(20))

        // Park the row's centre on the tab bar with slow swipes (they barely coast).
        var parked = false
        for _ in 0..<10 where !parked {
          let screen = try await driver.snapshot(of: E2E.appID, generation: 1)
          let bar = try #require(screen.root.preOrder.first { $0.role == .tabBar }).frame
          let node = try #require(
            screen.root.preOrder.first {
              $0.nativeType == "button" && $0.label == "Single-use card"
            })
          let shift = node.frame.center.y - bar.center.y
          parked = abs(shift) < bar.height / 4
          if !parked {
            let (x, from) = (screen.screen.width / 2, screen.screen.height / 2)
            try await driver.swipe(
              from: Point(x: x, y: from), to: Point(x: x, y: from - shift),
              duration: .milliseconds(Int(abs(shift) * 10)))
          }
        }
        try #require(parked, "Couldn't park the row under the tab bar")

        let outcome = try await driver.act(.tap, on: row, timeout: .seconds(10))
        #expect(outcome.method == .element)
        let opened = try await waitUntil(within: .seconds(5)) {
          let screen = try await driver.snapshot(of: E2E.appID, generation: 2)
          return screen.node(identifier: "suc.generate") != nil
            || screen.root.preOrder.contains { $0.label == "Got it" }
        }
        #expect(opened, "The card screen didn't open")
      }
    }

    /// `alert` and `handleAlert` on a system prompt: iOS's "Save Password?" sheet after signing in,
    /// which the system presents inside the app's tree. A fresh install makes iOS offer it.
    /// SpringBoard alerts: `springBoardAlert`; the app's own alerts: `DeviceIOSE2ETests`.
    @Test(.timeLimit(.minutes(30)))
    func systemAlert() async throws {
      // A Runner run before this one may have prevented the OS's prompts on the device (D28).
      try await withFixture(
        arguments: ["-crampetTestMode", "-crampetDisableAnimations"], reinstall: true,
        settings: DeviceSettings(preventsSystemPrompts: false)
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

    /// `hideKeyboard`: the email keyboard has no button that only hides it; the OTP number pad
    /// has the "Done" of a keyboard toolbar, which iOS 27 floats above the keyboard.
    @Test(.timeLimit(.minutes(30)))
    func hideKeyboard() async throws {
      try await withFixture(arguments: ["-crampetDisableAnimations"]) { driver in
        try await driver.act(.tap, on: .label("Sign in", type: "button"), timeout: .seconds(10))
        let email = try #require(Query(identifier: "signIn.email"))
        let password = try #require(Query(identifier: "signIn.password"))
        try await driver.act(
          .typeText("ada@example.com", replace: true), on: .element(email, expectedFrame: nil))
        let unsupported = await #expect(throws: CrampetError.self) {
          try await driver.hideKeyboard(in: E2E.appID)
        }
        #expect(unsupported?.code == .unsupported, "only Return leaves the email keyboard")

        try await driver.act(
          .typeText("correct horse", replace: true), on: .element(password, expectedFrame: nil))
        try await driver.act(.tap, on: .label("Continue", type: "button"))
        let onOTP = try await waitUntil(within: .seconds(10)) {
          // iOS may offer to save the password first.
          if try await driver.alert(in: E2E.appID, timeout: .zero) != nil {
            try await driver.handleAlert(.dismiss, in: E2E.appID, timeout: .seconds(2))
          }
          return try await driver.snapshot(of: E2E.appID, generation: 4)
            .node(identifier: "otp.code") != nil
        }
        try #require(onOTP)

        let code = try #require(Query(identifier: "otp.code"))
        try await driver.act(
          .typeText("123", replace: true), on: .element(code, expectedFrame: nil))
        // Straight away, while the number pad is still sliding in.
        try await driver.hideKeyboard(in: E2E.appID)
        #expect(
          try await waitUntil(within: .seconds(3)) {
            try await !driver.snapshot(of: E2E.appID, generation: 5).showsKeyboard
          })
        #expect(try await driver.value(of: "otp.code") == "123")
        // No keyboard: nothing to do.
        try await driver.hideKeyboard(in: E2E.appID)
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
        let denied = try await waitUntil(within: .seconds(5)) {
          try await driver.waitFor(identifier: "settings.locationStatus").label
            == "Location: denied"
        }
        #expect(denied, "The app never saw the denial")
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

    /// `E2E.withFixture`, through the `UIDriver` port.
    func withFixture(
      arguments: [String], reinstall: Bool = false, settings: DeviceSettings? = nil,
      test: String = #function, _ body: (XCUITestUIDriver) async throws -> Void
    ) async throws {
      try await E2E.withFixture(
        arguments: arguments, reinstall: reinstall, settings: settings, test: test
      ) { client, _ in
        try await body(XCUITestUIDriver(client: client))
      }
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

  /// Whether the app reaches `state` within 10 s.
  fileprivate func waitForState(_ state: AppState, of appID: String) async throws -> Bool {
    try await waitUntil(within: .seconds(10)) { try await appState(of: appID) == state }
  }

  /// The element with `identifier`, once a snapshot shows it (up to 10 s).
  fileprivate func waitFor(identifier: String) async throws -> ElementNode {
    let shown = try await poll(within: .seconds(10)) { try await node(identifier: identifier) }
    guard let shown else {
      throw CrampetError(code: .targetNotFound, message: "\(identifier) never showed")
    }
    return shown
  }

  /// Whether the element with `identifier` leaves the screen within 5 s.
  fileprivate func waitUntilGone(identifier: String) async throws -> Bool {
    try await waitUntil(within: .seconds(5)) { try await node(identifier: identifier) == nil }
  }

  fileprivate func value(of identifier: String) async throws -> String? {
    try await node(identifier: identifier)?.value
  }

  fileprivate func focusedIdentifiers() async throws -> [String?] {
    try await snapshot(of: E2E.appID, generation: 0).root.preOrder
      .filter { $0.traits.contains(.focused) }.map(\.identifier)
  }

  private func node(identifier: String) async throws -> ElementNode? {
    try await snapshot(of: E2E.appID, generation: 0).node(identifier: identifier)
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

  fileprivate var showsKeyboard: Bool {
    let screen = Rect(size: screen)
    return (root.preOrder + system.flatMap(\.preOrder)).contains {
      $0.role == .keyboard && $0.frame.intersects(screen)
    }
  }

  fileprivate func onScreen(label: String) -> Bool {
    let screen = Rect(size: screen)
    return root.preOrder.contains {
      ($0.label == label || $0.text == label) && $0.frame.intersection(screen) == $0.frame
    }
  }
}
