//
//  CrampetDriverUITests.swift
//  CrampetDriverUITests
//
//  Created by Crampet contributors.
//

import CrampetDriver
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
    try await Driver(token: environment[DriverEnvironment.token]).serve(port: port)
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
      try system.hideKeyboard(payload)
      return EmptyPayload()
    }
    router.handle(.screenshot) { _ in
      system.screenshot()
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
    let server = try HTTPServer(port: port) { request in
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
