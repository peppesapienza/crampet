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
    let snapshot = Self.snapshot(
      [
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
    let session = DeviceSession(appID: "app", driver: ScriptedDriver(screens: [Self.welcome]))
    let first = try await session.observe()
    let second = try await session.observe()
    #expect(first.root.children.map(\.ref) == [ElementRef(2), ElementRef(3), ElementRef(4)])
    #expect(second.root.children.map(\.ref) == first.root.children.map(\.ref))
  }

  @Test func refsOfElementsThatLeftAreStale() async throws {
    let driver = ScriptedDriver(screens: [Self.welcome, Self.signIn])
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .seconds(2), pollInterval: .milliseconds(10))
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
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .seconds(2), pollInterval: .milliseconds(10))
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
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .seconds(2), pollInterval: .milliseconds(10))
    let screen = try await session.observe()
    let continueButton = screen.root.children[1].ref
    let report = try await session.tap(continueButton)
    #expect(report.snapshot.root.children[2].ref != continueButton)
  }

  @Test func tapActsByIdentityAndReturnsTheSettledScreen() async throws {
    let driver = ScriptedDriver(screens: [Self.welcome, Self.signIn])
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .seconds(2), pollInterval: .milliseconds(10))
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
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .milliseconds(100),
      pollInterval: .milliseconds(10))
    let screen = try await session.observe()
    let report = try await session.tap(screen.root.children[2].ref)
    #expect(!report.changed)
  }

  @Test func systemSurfacesAreRefused() async throws {
    let driver = ScriptedDriver(
      screens: [Self.welcome], system: [Element(.alert, "Alert", label: "Allow notifications?")])
    let session = DeviceSession(appID: "app", driver: driver)
    let screen = try await session.observe()
    let error = await #expect(throws: CrampetError.self) {
      try await session.tap(screen.system[0].ref)
    }
    #expect(error?.code == .unsupported)
  }

  @Test func fillReplacesTheText() async throws {
    let driver = ScriptedDriver(screens: [Self.signIn])
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .milliseconds(50),
      pollInterval: .milliseconds(10))
    let screen = try await session.observe()
    _ = try await session.fill(screen.root.children[0].ref, with: "qa@example.com")
    #expect(
      driver.actions.first?.hasPrefix(#"type "qa@example.com" (replace) identifier="#) == true)
  }

  // MARK: Overlapping calls

  @Test(.timeLimit(.minutes(1)))
  func overlappingCallsRunInOrderAndNeverShareARef() async throws {
    let driver = GatedDriver(screens: [Self.welcome, Self.signIn])
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .seconds(2), pollInterval: .milliseconds(10))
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
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .seconds(2), pollInterval: .milliseconds(10))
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
    let (_, first) = refs.number(Self.snapshot([Element(.button, "Button", label: "A")]))
    let (_, second) = refs.number(
      Self.snapshot([
        Element(.button, "Button", label: "B"), Element(.button, "Button", label: "C"),
      ]))
    refs.commit(second)
    refs.commit(first)
    let (next, _) = refs.number(Self.snapshot([Element(.button, "Button", label: "D")]))
    #expect(next.root.ref == ElementRef(4), "e1–e3 were handed out by the second screen")
  }

  // MARK: - Helpers

  struct Element {
    let role: Role
    let nativeType: String
    var identifier: String?
    var label: String?
    var placeholder: String?

    init(
      _ role: Role, _ nativeType: String, identifier: String? = nil, label: String? = nil,
      placeholder: String? = nil
    ) {
      self.role = role
      self.nativeType = nativeType
      self.identifier = identifier
      self.label = label
      self.placeholder = placeholder
    }
  }

  /// One app with `elements` stacked 40 points apart, refs numbered from `firstRef`.
  static func snapshot(
    _ elements: [Element], system: [Element] = [], generation: Int = 1, firstRef: Int = 1
  ) -> Snapshot {
    var next = firstRef
    func ref() -> ElementRef {
      defer { next += 1 }
      return ElementRef(next)
    }
    func node(_ element: Element, at index: Int) -> ElementNode {
      ElementNode(
        ref: ref(), role: element.role, nativeType: element.nativeType,
        identifier: element.identifier, label: element.label,
        text: element.role == .staticText ? element.label : nil,
        placeholder: element.placeholder,
        frame: Rect(x: 0, y: Double(index) * 40, width: 100, height: 40))
    }
    let rootRef = ref()
    let children = elements.enumerated().map { node($1, at: $0) }
    let root = ElementNode(
      ref: rootRef, role: .application, nativeType: "Application",
      frame: Rect(x: 0, y: 0, width: 400, height: 800), children: children)
    return Snapshot(
      generation: generation, appID: "app", root: root,
      system: system.enumerated().map { node($1, at: $0) },
      screen: Size(width: 400, height: 800), takenAt: Date())
  }
}

/// Shows `screens[0]` until the first action, then each next screen in turn; records actions.
final class ScriptedDriver: ScreenOnlyDriver {
  private struct State {
    var screen = 0
    var actions: [String] = []
  }

  private let screens: [[DeviceSessionTests.Element]]
  private let system: [DeviceSessionTests.Element]
  private let state = Mutex(State())

  init(screens: [[DeviceSessionTests.Element]], system: [DeviceSessionTests.Element] = []) {
    self.screens = screens
    self.system = system
  }

  var actions: [String] { state.withLock { $0.actions } }

  func snapshot(of appID: String, generation: Int) async throws -> Snapshot {
    let screen = state.withLock { min($0.screen, screens.count - 1) }
    return DeviceSessionTests.snapshot(screens[screen], system: system, generation: generation)
  }

  func act(_ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration)
    async throws -> ActionOutcome
  {
    guard case .element(let query, let frame) = target else { throw CancellationError() }
    let verb =
      switch action {
      case .typeText(let text, let replace): "type \"\(text)\"\(replace ? " (replace)" : "")"
      default: "\(action)"
      }
    let expected = frame.map { " expected (\($0.x), \($0.y), \($0.width), \($0.height))" } ?? ""
    state.withLock {
      $0.actions.append("\(verb) \(query)\(expected)")
      $0.screen += 1
    }
    return ActionOutcome(method: .element, resolvedFrame: frame, matches: 1)
  }

  func hideKeyboard(in appID: String) async throws {}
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

  init(screens: [[DeviceSessionTests.Element]]) {
    scripted = ScriptedDriver(screens: screens)
  }

  /// Snapshots waiting at the gate.
  var suspended: Int { state.withLock { $0.waiting.count } }
  /// The generations of the snapshots taken, in order.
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

  func snapshot(of appID: String, generation: Int) async throws -> Snapshot {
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
    return try await scripted.snapshot(of: appID, generation: generation)
  }

  func act(_ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration)
    async throws -> ActionOutcome
  {
    try await scripted.act(action, on: target, in: appID, timeout: timeout)
  }

  func hideKeyboard(in appID: String) async throws {}
}
