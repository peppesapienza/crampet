import CrampetDeviceTestSupport
import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetDevice

/// `DeviceSession` and identity queries against a scripted `UIDriver`.
struct DeviceSessionTests {
  static let welcome: [Element] = [
    Element(.staticText, "Other", label: "Welcome"),
    Element(.button, "Button", identifier: "welcome.signIn", label: "Sign in"),
    Element(.button, "Button", label: "Create account"),
  ]
  static let signIn: [Element] = [
    Element(.textField, "TextField", identifier: "signIn.email", placeholder: "Email"),
    Element(.button, "Button", label: "Continue"),
  ]

  @Test func queriesPreferTheIdentifierThenTypeAndLabel() throws {
    let snapshot = Snapshot(stacking: [
      Element(.button, "Button", identifier: "pay", label: "Pay"),
      Element(.button, "Button", label: "Cancel"),
      Element(.staticText, "StaticText", label: "Cancel"),
      Element(.button, "Button", label: "Row"), Element(.button, "Button", label: "Row"),
      Element(.image, "Image"),
    ])
    let nodes = snapshot.root.children
    #expect(snapshot.query(for: nodes[0])?.description == #"identifier="pay""#)
    #expect(snapshot.query(for: nodes[1])?.description == #"type=Button label="Cancel""#)
    #expect(snapshot.query(for: nodes[2])?.description == #"type=StaticText label="Cancel""#)
    #expect(snapshot.query(for: nodes[4])?.description == #"type=Button label="Row" index=1"#)
    #expect(snapshot.query(for: nodes[5]) == nil)
  }

  @Test func unchangedElementsKeepTheirRefs() async throws {
    let session = DeviceSession(ScriptedDriver(screens: [Self.welcome]))
    let first = try await session.observe()
    let second = try await session.observe()
    #expect(first.root.children.map(\.ref) == [ElementRef(2), ElementRef(3), ElementRef(4)])
    #expect(second.root.children.map(\.ref) == first.root.children.map(\.ref))
  }

  @Test func refsOfElementsThatLeftAreStale() async throws {
    let driver = ScriptedDriver(screens: [Self.welcome, Self.signIn])
    let session = DeviceSession(driver)
    let welcome = try await session.observe()
    let createAccount = welcome.root.children[2].ref
    _ = try await session.tap(welcome.root.children[1].ref)

    let error = await #expect(throws: CrampetError.self) { try await session.tap(createAccount) }
    #expect(error?.code == .invalidArguments)
    #expect(driver.actions.count == 1)
  }

  @Test func batchedActionsOnUntouchedElementsWork() async throws {
    // Filling the email shows the keyboard (a new screen); the password field didn't move.
    let withKeyboard = Self.signIn + [Element(.keyboard, "Keyboard")]
    let driver = ScriptedDriver(screens: [Self.signIn, withKeyboard, withKeyboard])
    let session = DeviceSession(driver)
    let screen = try await session.observe()
    let (email, continueButton) = (screen.root.children[0].ref, screen.root.children[1].ref)

    let first = try await session.fill(email, with: "qa@example.com")
    #expect(first.changed)
    _ = try await session.tap(continueButton)
    #expect(driver.actions.count == 2)
  }

  @Test func theSameIdentityElsewhereIsANewElement() async throws {
    // "Continue" on the next screen sits lower: same identity, different element.
    let next = [
      Element(.staticText, "StaticText", label: "Done"),
      Element(.staticText, "StaticText", label: "All set"), Self.signIn[1],
    ]
    let driver = ScriptedDriver(screens: [Self.signIn, next])
    let session = DeviceSession(driver)
    let screen = try await session.observe()
    let continueButton = screen.root.children[1].ref
    let report = try await session.tap(continueButton)
    #expect(report.snapshot.root.children[2].ref != continueButton)
  }

  @Test func tapActsByIdentityAndReturnsTheSettledScreen() async throws {
    let driver = ScriptedDriver(screens: [Self.welcome, Self.signIn])
    let session = DeviceSession(driver)
    let screen = try await session.observe()
    let signIn = screen.root.children[1]

    let report = try await session.tap(signIn.ref)
    #expect(report.changed)
    #expect(report.snapshot.root.children.compactMap(\.identifier) == ["signIn.email"])
    let latest = await session.latest
    #expect(latest == report.snapshot)
    #expect(
      driver.actions == [
        "tap identifier=\"welcome.signIn\" expected (0.0, 40.0, 100.0, 40.0)"
      ])
  }

  @Test func noVisibleChangeIsReported() async throws {
    let driver = ScriptedDriver(screens: [Self.welcome])
    let session = DeviceSession(driver, settleTimeout: .milliseconds(100))
    let screen = try await session.observe()
    let report = try await session.tap(screen.root.children[2].ref)
    #expect(!report.changed)
  }

  @Test func aLayoutThatOnlyMovesIsNoChange() async throws {
    // The keyboard comes back from below the screen and lifts the form, but the app ignored the
    // tap (#149).
    let driver = ScriptedDriver(screens: [Self.form(lifted: false), Self.form(lifted: true)])
    let session = DeviceSession(driver, settleTimeout: .milliseconds(100))
    let screen = try await session.observe()
    let report = try await session.tap(screen.root.children[1].ref)
    #expect(!report.changed)
    #expect(report.snapshot.root.children[1].frame.y == 253)
  }

  @Test func aMovedLayoutThatShowsMoreIsAChange() async throws {
    let answered =
      Self.form(lifted: true) + [Element(.staticText, "StaticText", label: "Signing in")]
    let driver = ScriptedDriver(screens: [Self.form(lifted: false), answered])
    let session = DeviceSession(driver, settleTimeout: .seconds(2))
    let screen = try await session.observe()
    let report = try await session.tap(screen.root.children[1].ref)
    #expect(report.changed)
  }

  /// The sign-in form, centred on the screen above a keyboard minimized below it, or lifted by the
  /// keyboard back on screen.
  private static func form(lifted: Bool) -> [Element] {
    let top: Double = lifted ? 253 : 400
    let fields = Self.signIn.enumerated().map { index, element in
      var element = element
      element.frame = Rect(x: 0, y: top - 40 + Double(index) * 40, width: 100, height: 40)
      return element
    }
    let keyboard = Rect(x: 0, y: lifted ? 574 : 830, width: 400, height: 226)
    return fields + [Element(.keyboard, "Keyboard", frame: keyboard)]
  }

  @Test func systemSurfacesAreRefused() async throws {
    let driver = ScriptedDriver(
      screens: [Self.welcome], system: [Element(.alert, "Alert", label: "Allow notifications?")])
    let session = DeviceSession(driver)
    let screen = try await session.observe()
    let error = await #expect(throws: CrampetError.self) {
      try await session.tap(screen.system[0].ref)
    }
    #expect(error?.code == .unsupported)
  }

  // MARK: Settling

  @Test func settlingSkipsSystemSurfacesOnItsFirstPollOnly() async throws {
    let alert = Element(.alert, "Alert", label: "Allow notifications?")
    let driver = ScriptedDriver(screens: [Self.welcome, Self.signIn], system: [alert])
    let session = DeviceSession(driver)
    let screen = try await session.observe()

    let report = try await session.tap(screen.root.children[1].ref)
    #expect(report.changed)
    // The observe, then the settle: the app's tree alone, and the screen it commits.
    #expect(driver.snapshots == [true, false, true])
    #expect(report.snapshot.system.map(\.label) == ["Allow notifications?"])
    #expect(await session.latest == report.snapshot)
  }

  @Test func aSystemSurfaceThatCameUpIsConfirmedByAnotherSnapshot() async throws {
    // The tap brings up a system prompt over an app that stays as it was: the first poll can't
    // vouch for the prompt, so the second isn't taken as settled.
    let alert = Element(.alert, "Alert", label: "Allow notifications?")
    let driver = ScriptedDriver(
      screens: [Self.welcome, Self.welcome], system: [alert], systemFromScreen: 1)
    let session = DeviceSession(driver)
    let screen = try await session.observe()
    #expect(screen.system.isEmpty)

    let report = try await session.tap(screen.root.children[1].ref)
    #expect(report.changed)
    #expect(driver.snapshots == [true, false, true, true])
    #expect(report.snapshot.system.map(\.label) == ["Allow notifications?"])
  }

  @Test func aSettleThatTimesOutStillCommitsTheSystemSurfaces() async throws {
    let alert = Element(.alert, "Alert", label: "Allow notifications?")
    let driver = ScriptedDriver(screens: [Self.welcome], system: [alert])
    let session = DeviceSession(driver, settleTimeout: .zero)
    let screen = try await session.observe()

    let report = try await session.tap(screen.root.children[2].ref)
    #expect(!report.changed)
    #expect(driver.snapshots.last == true)
    #expect(report.snapshot.system.count == 1)
  }

  // MARK: The latest snapshot, while it's recent

  @Test func theLatestSnapshotIsRecentWithinTheReuseWindow() async throws {
    let driver = ScriptedDriver(screens: [Self.welcome, Self.signIn])
    let session = DeviceSession(
      appID: "app", driver: driver, pollInterval: .milliseconds(10),
      reuseWindow: .milliseconds(300))
    #expect(try await session.latestCommitted()?.recent == nil, "no screen yet")

    let welcome = try await session.observe()
    #expect(try await session.latestCommitted()?.recent == welcome)
    let report = try await session.tap(welcome.root.children[1].ref)
    #expect(try await session.latestCommitted()?.recent == report.snapshot)
    let asked = driver.snapshots.count

    try await Task.sleep(for: .milliseconds(400))
    #expect(try await session.latestCommitted()?.recent == nil)
    #expect(await session.latest == report.snapshot)
    #expect(driver.snapshots.count == asked, "it never asks the driver")
  }

  @Test func aZeroReuseWindowNeverReusesTheLatestSnapshot() async throws {
    let session = DeviceSession(
      appID: "app", driver: ScriptedDriver(screens: [Self.welcome]), reuseWindow: .zero)
    try await session.observe()
    #expect(try await session.latestCommitted()?.recent == nil)
  }

  @Test func fillReplacesTheText() async throws {
    let driver = ScriptedDriver(screens: [Self.signIn])
    let session = DeviceSession(driver, settleTimeout: .milliseconds(50))
    let screen = try await session.observe()
    _ = try await session.fill(screen.root.children[0].ref, with: "qa@example.com")
    #expect(
      driver.actions.first?.hasPrefix(#"type "qa@example.com" (replace) identifier="#) == true)
  }

  // MARK: Overlapping calls

  @Test(.timeLimit(.minutes(1)))
  func overlappingCallsRunInOrderAndNeverShareARef() async throws {
    let driver = GatedDriver(screens: [Self.welcome, Self.signIn])
    let session = DeviceSession(driver)
    let welcome = try await session.observe()

    driver.close()
    let tap = Task { try await session.tap(welcome.root.children[1].ref) }
    try await driver.waitUntilSuspended()
    let observe = Task { try await session.observe() }
    try await Task.sleep(for: .milliseconds(100))
    #expect(driver.suspended == 1, "the observe waits for the tap instead of reaching the driver")
    driver.open()

    let tapped = try await tap.value
    let observed = try await observe.value
    #expect(observed.generation > tapped.snapshot.generation)
    #expect(await session.latest == observed)
    #expect(driver.snapshotGenerations.last == observed.generation)

    // A ref names one element across every screen the agent was shown.
    var elements: [ElementRef: String] = [:]
    for screen in [welcome, tapped.snapshot, observed] {
      for node in screen.root.preOrder {
        let element =
          "\(node.nativeType) \(node.identifier ?? "") \(node.label ?? "") \(node.frame)"
        #expect(elements[node.ref, default: element] == element, "\(node.ref) reused")
        elements[node.ref] = element
      }
    }
  }

  @Test(.timeLimit(.minutes(1)))
  func cancellingAWaitingCallRemovesItFromTheQueue() async throws {
    let driver = GatedDriver(screens: [Self.welcome, Self.signIn])
    let session = DeviceSession(driver)
    let welcome = try await session.observe()

    driver.close()
    let tap = Task { try await session.tap(welcome.root.children[1].ref) }
    try await driver.waitUntilSuspended()
    let createAccount = Task { try await session.tap(welcome.root.children[2].ref) }
    try await Task.sleep(for: .milliseconds(50))
    createAccount.cancel()
    await #expect(throws: CancellationError.self) { try await createAccount.value }
    driver.open()

    _ = try await tap.value
    _ = try await session.observe()  // the queue isn't stuck behind the cancelled call
    #expect(driver.scripted.actions.count == 1)
  }

  @Test func refNumbersNeverGoBackwards() {
    // Two screens numbered against the same memory, then committed out of order.
    var refs = SessionRefs()
    let (_, first) = refs.number(Snapshot(stacking: [Element(.button, "Button", label: "A")]))
    let (_, second) = refs.number(
      Snapshot(stacking: [
        Element(.button, "Button", label: "B"), Element(.button, "Button", label: "C"),
      ]))
    refs.commit(second)
    refs.commit(first)
    let (next, _) = refs.number(Snapshot(stacking: [Element(.button, "Button", label: "D")]))
    #expect(next.root.ref == ElementRef(4), "e1–e3 were handed out by the second screen")
  }

  // MARK: - Helpers

  typealias Element = ScriptedDriver.Element
}

/// A `ScriptedDriver` whose snapshots wait while the gate is closed (or until their call is
/// cancelled).
final class GatedDriver: ScreenOnlyDriver {
  private struct State {
    var closed = false
    var waiting: [UUID: CheckedContinuation<Void, Never>] = [:]
    var generations: [Int] = []
  }

  let scripted: ScriptedDriver
  private let state = Mutex(State())

  init(screens: [[ScriptedDriver.Element]]) {
    scripted = ScriptedDriver(screens: screens)
  }

  var suspended: Int { state.withLock { $0.waiting.count } }
  var snapshotGenerations: [Int] { state.withLock { $0.generations } }

  func close() { state.withLock { $0.closed = true } }

  func open() {
    let waiting = state.withLock { state in
      state.closed = false
      defer { state.waiting = [:] }
      return state.waiting.values
    }
    for snapshot in waiting { snapshot.resume() }
  }

  func waitUntilSuspended() async throws {
    let deadline = ContinuousClock.now + .seconds(2)
    while suspended == 0 {
      guard ContinuousClock.now < deadline else { throw CancellationError() }
      try await Task.sleep(for: .milliseconds(5))
    }
  }

  func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool) async throws
    -> Snapshot
  {
    let id = UUID()
    await withTaskCancellationHandler {
      await withCheckedContinuation { (gate: CheckedContinuation<Void, Never>) in
        let wait = state.withLock { state in
          if state.closed, !Task.isCancelled { state.waiting[id] = gate }
          return state.waiting[id] != nil
        }
        if !wait { gate.resume() }
      }
    } onCancel: {
      state.withLock { $0.waiting.removeValue(forKey: id) }?.resume()
    }
    try Task.checkCancellation()
    state.withLock { $0.generations.append(generation) }
    return try await scripted.snapshot(
      of: appID, generation: generation, includingSystemSurfaces: includingSystemSurfaces)
  }

  func act(_ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration)
    async throws -> ActionOutcome
  {
    try await scripted.act(action, on: target, in: appID, timeout: timeout)
  }

  func hideKeyboard(in appID: String) async throws {}
}
