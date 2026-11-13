import CrampetDevice
import CrampetDeviceTestSupport
import CrampetPrimitives
import Foundation
import Synchronization
import Testing

/// `DeviceSession`'s waits (`waitUntil`, `waitUntilForeground`) and `scroll`, against drivers that
/// turn pages or report app states.
struct WaitAndScrollTests {
  private static let spinner = Page(.staticText(label: "Loading…"))
  private static let loaded = Page(.button(label: "Continue"))

  @Test func waitReturnsTheFirstScreenThatHoldsAndKeepsItsRefs() async throws {
    let driver = PagedDriver([Self.spinner, Self.spinner, Self.loaded], turns: .onSnapshot)
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .milliseconds(50),
      pollInterval: .milliseconds(5))
    let report = try await session.waitUntil(timeout: .seconds(2)) { $0.has(label: "Continue") }

    #expect(report.held)
    #expect(driver.snapshots == 3)
    #expect(await session.latest == report.snapshot)
    let button = try #require(report.snapshot.root.children.first)
    _ = try await session.tap(button.ref)
    #expect(driver.actions == [#"tap type=Button label="Continue""#])
  }

  @Test func aWaitThatTimesOutReportsTheLastScreenAndKeepsItsPace() async throws {
    let driver = PagedDriver([Self.spinner], turns: .onSnapshot)
    let session = DeviceSession(appID: "app", driver: driver, pollInterval: .milliseconds(10))
    let clock = ContinuousClock()
    let start = clock.now
    let report = try await session.waitUntil(timeout: .milliseconds(400)) {
      $0.has(label: "Continue")
    }

    #expect(!report.held)
    #expect(report.snapshot.has(label: "Loading…"))
    #expect(await session.latest == report.snapshot)
    #expect(clock.now - start < .seconds(1))
    // Up to forty polls 10 ms apart; doubling the interval (10, 20, … 160 ms) would fit seven.
    #expect(driver.snapshots > 7)
  }

  @Test func aThrowingConditionEndsTheWait() async throws {
    let driver = PagedDriver([Self.spinner], turns: .onSnapshot)
    let session = DeviceSession(appID: "app", driver: driver, pollInterval: .milliseconds(5))
    let error = await #expect(throws: CrampetError.self) {
      try await session.waitUntil(timeout: .seconds(2)) { _ in
        throw CrampetError(code: .invalidArguments, message: "no such variable")
      }
    }
    #expect(error?.code == .invalidArguments)
    #expect(driver.snapshots == 1)
  }

  @Test func scrollSwipesThroughTheLargestScrollViewOnScreen() async throws {
    // A list that runs past the bottom of the screen, and a smaller horizontal carousel.
    let list = Node.list(frame: Rect(x: 0, y: 100, width: 400, height: 1000))
    let carousel = Node.list(frame: Rect(x: 0, y: 0, width: 400, height: 90))
    let first = Page(carousel, list, .staticText(label: "Row 1"))
    let second = Page(carousel, list, .staticText(label: "Row 9"))
    let driver = PagedDriver([first, second], turns: .onSwipe)
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .milliseconds(200),
      pollInterval: .milliseconds(5))
    try await session.observe()

    let report = try await session.scroll(.down)
    #expect(report.changed)
    #expect(report.snapshot.has(label: "Row 9"))
    // The list's visible part is y 100…800: from 70% (590) to 30% (310), down the middle.
    #expect(driver.swipes == [Swipe(from: Point(x: 200, y: 590), to: Point(x: 200, y: 310))])

    let back = try await session.scroll(.left)
    #expect(back.changed == false, "Last page: the content didn't move")
    // Left and right prefer the wider carousel: from 30% to 70% across it.
    #expect(driver.swipes.last == Swipe(from: Point(x: 120, y: 45), to: Point(x: 280, y: 45)))
  }

  @Test func scrollUsesTheNamedContainerOrElseTheScreen() async throws {
    let row = Node.staticText(label: "Row 1", frame: Rect(x: 0, y: 200, width: 400, height: 100))
    let driver = PagedDriver([Page(row)], turns: .onSwipe)
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .milliseconds(50),
      pollInterval: .milliseconds(5))
    let screen = try await session.observe()

    _ = try await session.scroll(.up)
    #expect(driver.swipes == [Swipe(from: Point(x: 200, y: 240), to: Point(x: 200, y: 560))])
    _ = try await session.scroll(.down, in: screen.root.children[0].ref)
    #expect(driver.swipes.last == Swipe(from: Point(x: 200, y: 270), to: Point(x: 200, y: 230)))
  }

  @Test func firstChangeEndsOnTheFirstScreenThatDiffersAndCommitsItUnsettled() async throws {
    let start = Page(.button(label: "Go"))
    let moving = Page(.button(label: "Go"), .staticText(label: "Loading"))
    let other = Page(.button(label: "Go"), .staticText(label: "Loading"), .staticText(label: "…"))
    // Turns on every snapshot: the observe shows the first, the tap's polls the second and third.
    let driver = PagedDriver([start, start, moving, other], turns: .onSnapshot)
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .seconds(2), pollInterval: .milliseconds(5))
    let screen = try await session.observe()
    #expect(try await session.latestCommitted()?.isSettled == true)

    let report = try await session.tap(screen.root.children[0].ref, settling: .firstChange)
    #expect(report.changed)
    #expect(report.snapshot.has(label: "Loading"))
    #expect(!report.snapshot.has(label: "…"), "it didn't wait for a second snapshot to agree")
    #expect(driver.snapshots == 3)
    #expect(await session.latest == report.snapshot)
    #expect(try await session.latestCommitted()?.isSettled == false)

    let observed = try await session.observe()
    #expect(try await session.latestCommitted()?.snapshot == observed)
    #expect(try await session.latestCommitted()?.isSettled == true)
  }

  @Test func firstChangeTimesOutOnAScreenThatNeverChanges() async throws {
    let driver = PagedDriver([Page(.button(label: "Go"))], turns: .onSnapshot)
    let session = DeviceSession(
      appID: "app", driver: driver, settleTimeout: .milliseconds(100),
      pollInterval: .milliseconds(10))
    let screen = try await session.observe()

    let clock = ContinuousClock()
    let start = clock.now
    let report = try await session.tap(screen.root.children[0].ref, settling: .firstChange)
    #expect(!report.changed)
    #expect(clock.now - start >= .milliseconds(100))
    #expect(try await session.latestCommitted()?.isSettled == false)
  }

  @Test func waitUntilCanCompareASnapshotWithTheOneBefore() async throws {
    let frames = [100.0, 120, 140, 140, 140].map {
      Page(.staticText(label: "Row", frame: Rect(x: 0, y: $0, width: 100, height: 44)))
    }
    let driver = PagedDriver(frames, turns: .onSnapshot)
    let session = DeviceSession(
      appID: "app", driver: driver, pollInterval: .milliseconds(5))
    let report = try await session.waitUntil(timeout: .seconds(2), comparedWith: nil) {
      snapshot, previous in
      previous?.root.children.first?.frame == snapshot.root.children.first?.frame
    }
    #expect(report.held)
    #expect(driver.snapshots == 4, "the first poll has nothing to compare with")
    let seed = Page(.staticText(label: "Row", frame: Rect(x: 0, y: 140, width: 100, height: 44)))
    let seeded = try await DeviceSession(
      appID: "app", driver: PagedDriver([seed], turns: .onSnapshot), pollInterval: .milliseconds(5)
    ).waitUntil(timeout: .seconds(2), comparedWith: seed.snapshot(generation: 0)) {
      snapshot, previous in
      previous?.root.children.first?.frame == snapshot.root.children.first?.frame
    }
    #expect(seeded.held)
  }

  @Test func waitsForTheAppToComeToTheForeground() async throws {
    let driver = LaunchingDriver([.notRunning, .background, .foreground])
    let session = DeviceSession(appID: "app", driver: driver, pollInterval: .milliseconds(5))
    try await session.waitUntilForeground(timeout: .seconds(2))
    #expect(driver.asked == 3)
    #expect(try await session.appState() == .foreground)
  }

  @Test func aLaunchMakesTheLatestSnapshotOld() async throws {
    let session = DeviceSession(
      appID: "app", driver: LaunchingDriver([.foreground]), pollInterval: .milliseconds(5),
      reuseWindow: .seconds(60))
    let before = try await session.observe()
    #expect(try await session.latestCommitted()?.recent == before)

    try await session.waitUntilForeground(timeout: .seconds(2))
    #expect(try await session.latestCommitted()?.recent == nil)
    #expect(await session.latest == before, "refs still resolve against it")
  }

  @Test func anAppThatStaysInTheBackgroundIsNotRunning() async throws {
    let session = DeviceSession(
      appID: "app", driver: LaunchingDriver([.background]), pollInterval: .milliseconds(5))
    let error = await #expect(throws: CrampetError.self) {
      try await session.waitUntilForeground(timeout: .milliseconds(50))
    }
    #expect(error?.code == .appNotRunning)
    #expect(error?.message.hasSuffix("it's background") == true)
  }
}

// MARK: - Helpers

/// One element of a page; its ref is given when the page is shown.
private struct Node {
  let role: Role
  let nativeType: String
  var label: String?
  var frame: Rect
  var traits: ElementNode.Traits = .enabled

  static func button(label: String) -> Node {
    Node(role: .button, nativeType: "Button", label: label, frame: defaultFrame)
  }

  static func staticText(label: String, frame: Rect = defaultFrame) -> Node {
    Node(role: .staticText, nativeType: "StaticText", label: label, frame: frame)
  }

  static func list(frame: Rect) -> Node {
    Node(
      role: .list, nativeType: "CollectionView", frame: frame, traits: [.enabled, .scrollable])
  }

  static let defaultFrame = Rect(x: 0, y: 100, width: 300, height: 44)
}

/// The app's elements on one screen of 400×800 points.
private struct Page: Sendable {
  let nodes: [Node]

  init(_ nodes: Node...) {
    self.nodes = nodes
  }

  func snapshot(generation: Int) -> Snapshot {
    let children = nodes.enumerated().map { index, node in
      ElementNode(
        ref: ElementRef(index + 2), role: node.role, nativeType: node.nativeType,
        label: node.label, text: node.role == .staticText ? node.label : nil, frame: node.frame,
        traits: node.traits)
    }
    let root = ElementNode(
      ref: ElementRef(1), role: .application, nativeType: "Application",
      frame: Rect(x: 0, y: 0, width: 400, height: 800), children: children)
    return Snapshot(
      generation: generation, appID: "app", root: root, system: [],
      screen: Size(width: 400, height: 800), takenAt: .now)
  }
}

extension Node: Sendable {}

private struct Swipe: Equatable {
  let from: Point
  let to: Point
}

extension Snapshot {
  fileprivate func has(label: String) -> Bool {
    root.preOrder.contains { $0.label == label }
  }
}

/// Shows its pages in turn, moving to the next on every snapshot or on every swipe, and staying on
/// the last; records swipes and actions.
private final class PagedDriver: ScreenOnlyDriver {
  enum Turn { case onSnapshot, onSwipe }

  private struct State {
    var page = 0
    var snapshots = 0
    var swipes: [Swipe] = []
    var actions: [String] = []
  }

  private let pages: [Page]
  private let turns: Turn
  private let state = Mutex(State())

  init(_ pages: [Page], turns: Turn) {
    self.pages = pages
    self.turns = turns
  }

  var snapshots: Int { state.withLock { $0.snapshots } }
  var swipes: [Swipe] { state.withLock { $0.swipes } }
  var actions: [String] { state.withLock { $0.actions } }

  func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool) async throws
    -> Snapshot
  {
    let page = state.withLock { state in
      defer {
        state.snapshots += 1
        if turns == .onSnapshot { state.page = min(state.page + 1, pages.count - 1) }
      }
      return state.page
    }
    return pages[page].snapshot(generation: generation)
  }

  func swipe(from start: Point, to end: Point, duration: Duration) async throws {
    state.withLock { state in
      state.swipes.append(Swipe(from: start, to: end))
      if turns == .onSwipe { state.page = min(state.page + 1, pages.count - 1) }
    }
  }

  func act(_ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration)
    async throws -> ActionOutcome
  {
    guard case .element(let query, let frame) = target else { throw CancellationError() }
    state.withLock { $0.actions.append("\(action) \(query)") }
    return ActionOutcome(method: .element, resolvedFrame: frame, matches: 1)
  }

  func hideKeyboard(in appID: String) async throws {}
}

/// Reports its app states in turn, staying on the last; counts how often it's asked.
private final class LaunchingDriver: ScreenOnlyDriver {
  private let states: [AppState]
  private let calls = Mutex(0)

  init(_ states: [AppState]) {
    self.states = states
  }

  var asked: Int { calls.withLock { $0 } }

  func appState(of appID: String) async throws -> AppState {
    calls.withLock { calls in
      defer { calls += 1 }
      return states[min(calls, states.count - 1)]
    }
  }

  func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool) async throws
    -> Snapshot
  {
    Snapshot(stacking: [], generation: generation)
  }

  func act(_ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration)
    async throws -> ActionOutcome
  { throw CancellationError() }

  func hideKeyboard(in appID: String) async throws {}
}
