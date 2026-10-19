import CrampetDriver
import CrampetHTTP
import CrampetPrimitives
import Synchronization
import XCTest

/// Not a test: the entry point of CrampetDriver. The host launches it with `xcodebuild
/// test-without-building`, passing `TEST_RUNNER_CRAMPET_DRIVER_PORT` / `_TOKEN`, and it serves
/// the driver API until `/v1/shutdown`.
final class CrampetDriverUITests: XCTestCase {
  @MainActor
  func testServe() async throws {
    let environment = ProcessInfo.processInfo.environment
    guard let port = environment[DriverEnvironment.port].flatMap(UInt16.init) else {
      throw XCTSkip("\(DriverEnvironment.port) not set; launch the driver through Crampet")
    }
    XCTestIssues.isServing = true
    defer { XCTestIssues.isServing = false }
    try await Driver(token: environment[DriverEnvironment.token]).serve(port: port)
  }

  /// While serving, a failure XCTest records (e.g. tapping an element that vanished) is handed to
  /// the request that caused it instead of failing this "test". `continueAfterFailure` stays
  /// true: setting it false would unwind `testServe` itself.
  override func record(_ issue: XCTIssue) {
    if XCTestIssues.isServing {
      XCTestIssues.append(issue.compactDescription)
    } else {
      super.record(issue)
    }
  }
}

/// XCTest failures recorded while the driver serves, waiting to become `DriverError`s.
///
/// `catching` claims the ones raised by the XCTest call it wraps; a command handler fails with
/// any left over when it finishes (`throwPending`). A `Mutex` because `record(_:)` isn't
/// main-actor isolated.
enum XCTestIssues {
  private struct State {
    var isServing = false
    var pending: [String] = []
  }

  private static let state = Mutex(State())

  static var isServing: Bool {
    get { state.withLock { $0.isServing } }
    set { state.withLock { $0.isServing = newValue } }
  }

  static func append(_ issue: String) {
    state.withLock { $0.pending.append(issue) }
  }

  /// Runs `body` and returns the issues it recorded, removing them from the pending list.
  static func capturing<T>(_ body: () -> T) -> (T, [String]) {
    let start = state.withLock { $0.pending.count }
    let result = body()
    let issues = state.withLock { state in
      defer { state.pending.removeSubrange(start...) }
      return Array(state.pending[start...])
    }
    return (result, issues)
  }

  /// Forgets issues left by an earlier request.
  static func discardPending() {
    state.withLock { $0.pending = [] }
  }

  /// `XCTEST_EXCEPTION` (or `NOT_FOCUSED`) for the first issue recorded since `discardPending`.
  static func throwPending() throws(DriverError) {
    guard let issue = state.withLock({ $0.pending.first }) else { return }
    discardPending()
    throw DriverError(
      code: issue.localizedCaseInsensitiveContains("focus") ? .notFocused : .xctestException,
      message: issue)
  }
}

@MainActor
final class Driver {
  private let router: DriverRouter
  private let startedAt = ContinuousClock.now
  private var shutdown: CheckedContinuation<Void, Never>?

  init(token: String?) {
    router = DriverRouter(token: token)
    let snapshots = SnapshotReader()
    let actions = ActionPerformer()
    let system = SystemActions()
    let frames = FrameCapture(router: router)

    // Every handler is registered here, before `serve`, so the list is complete when read.
    router.handle(.health) { [unowned router, startedAt] _ in
      HealthInfo(
        driverVersion: "0.1.0",
        platform: .ios,
        osVersion: UIDevice.current.systemVersion,
        deviceName: UIDevice.current.name,
        uptimeMs: (ContinuousClock.now - startedAt).milliseconds,
        supportedCommands: router.supportedCommands
      )
    }
    router.handle(.activate) { payload in
      let app = XCUIApplication(bundleIdentifier: payload.appId)
      app.activate()
      return AppStatus(appId: payload.appId, state: AppStatus.State(app.state))
    }
    router.handle(.appState) { payload in
      AppStatus(
        appId: payload.appId,
        state: AppStatus.State(XCUIApplication(bundleIdentifier: payload.appId).state))
    }
    router.handle(.snapshot) { payload throws(DriverError) in
      try snapshots.snapshot(payload)
    }
    router.handle(.act) { payload throws(DriverError) in
      try await actions.perform(payload)
    }
    router.handle(.alert) { payload throws(DriverError) in
      try await system.alert(payload)
    }
    router.handle(.swipe) { payload throws(DriverError) in
      try system.swipe(payload)
      return EmptyPayload()
    }
    router.handle(.pressButton) { payload throws(DriverError) in
      try system.press(payload)
      return EmptyPayload()
    }
    router.handle(.hideKeyboard) { payload throws(DriverError) in
      try await system.hideKeyboard(payload)
      return EmptyPayload()
    }
    router.handle(.screenshot) { _ in
      system.screenshot()
    }
    router.handle(.screenFrame) { payload throws(DriverError) in
      try await frames.frame(payload)
    }
    router.handle(.shutdown) { [unowned self] _ in
      // Let the response go out before the test method returns and the runner exits.
      Task {
        try? await Task.sleep(for: .milliseconds(200))
        self.shutdown?.resume()
      }
      return EmptyPayload()
    }
  }

  func serve(port: UInt16) async throws {
    let router = router
    let server = HTTPServer(port: port) { request in
      await router.respond(to: request)
    }
    try await server.start()
    await withCheckedContinuation { shutdown = $0 }
    server.stop()
  }
}

extension AppStatus.State {
  init(_ state: XCUIApplication.State) {
    self =
      switch state {
      case .notRunning: .notRunning
      case .runningBackground, .runningBackgroundSuspended: .background
      case .runningForeground: .foreground
      default: .unknown
      }
  }
}
