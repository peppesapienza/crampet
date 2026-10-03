import CrampetDevice
import CrampetDriver
import CrampetHTTP
import CrampetPrimitives
import Foundation
import Synchronization
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetProcesses

/// `DriverProcess` supervision without a simulator: the fake runner "launches" an in-process driver
/// that serves the real `DriverRouter` on the port and token passed through the environment.
struct DriverProcessTests {
  let log = FileManager.default.temporaryDirectory.appending(path: "crampet-driver-\(UUID()).log")

  func makeProcess(_ runner: FakeProcessRunner, startTimeout: Duration = .seconds(10))
    -> DriverProcess<FakeProcessRunner>
  {
    DriverProcess(
      xctestrun: URL(filePath: "/cache/Products/CrampetDriver.xctestrun"),
      device: DeviceID("UDID-1"),
      log: log,
      runner: runner,
      startTimeout: startTimeout,
      pollInterval: .milliseconds(50)
    )
  }

  @Test func startLaunchesTheDriverAndWaitsUntilHealthy() async throws {
    let drivers = Drivers()
    let runner = FakeProcessRunner(starter: { command, _ in try drivers.launch(command) })
    let process = makeProcess(runner)
    #expect(await process.state == .idle)

    let client = try await process.start()
    #expect(await process.state == .ready)
    #expect(try await client.send(.health).deviceName == "In-process driver")
    #expect(await process.health?.supportedCommands == ["/v1/health", "/v1/shutdown"])

    let command = try #require(runner.commands.first)
    #expect(command.executable.path == "/usr/bin/xcrun")
    #expect(
      command.arguments == [
        "xcodebuild", "test-without-building",
        "-xctestrun", "/cache/Products/CrampetDriver.xctestrun",
        "-destination", "id=UDID-1",
        "-only-testing:CrampetDriverUITests/CrampetDriverUITests/testServe",
      ])
    #expect(command.environment["TEST_RUNNER_CRAMPET_DRIVER_PORT"] == "\(client.baseURL.port!)")
    #expect((command.environment["TEST_RUNNER_CRAMPET_DRIVER_TOKEN"]?.count ?? 0) >= 32)

    _ = try await process.start()
    #expect(runner.commands.count == 1, "start() on a ready driver reuses it")

    await process.stop()
    #expect(await process.state == .stopped)
    #expect(await process.client == nil)
    #expect(await process.health == nil)
    #expect(drivers.last?.shutdowns == 1)
    #expect(drivers.last?.signals == [], "a clean shutdown needs no signal")
  }

  @Test func exitBeforeHealthyIsDriverStartFailed() async throws {
    try "Testing failed:\n\tCrampetDriverUITests-Runner encountered an error\n".write(
      to: log, atomically: true, encoding: .utf8)
    defer { try? FileManager.default.removeItem(at: log) }
    let runner = FakeProcessRunner(starter: { _, _ in
      let process = FakeRunningProcess()
      Task {
        try? await Task.sleep(for: .milliseconds(100))
        process.exit.finish(65)
      }
      return process
    })
    let process = makeProcess(runner)

    let error = await #expect(throws: CrampetError.self) { try await process.start() }
    #expect(error?.code == .driverStartFailed)
    #expect(error?.message.contains("status 65") == true)
    #expect(error?.hint?.contains(log.path) == true)
    #expect(error?.hint?.contains("encountered an error") == true)
    #expect(await process.state == .exited(65))
  }

  @Test func notHealthyInTimeIsDriverStartFailedAndStopsTheProcess() async throws {
    let signals = Mutex<[Int32]>([])
    let runner = FakeProcessRunner(starter: { _, _ in
      FakeRunningProcess { signal in signals.withLock { $0.append(signal) } }
    })
    let process = makeProcess(runner, startTimeout: .milliseconds(400))

    let error = await #expect(throws: CrampetError.self) { try await process.start() }
    #expect(error?.code == .driverStartFailed)
    #expect(error?.message.contains("didn't become healthy") == true)
    #expect(signals.withLock { $0 } == [SIGINT])
    #expect(await process.state == .stopped)
  }

  @Test func otherProtocolVersionIsRefused() async throws {
    let drivers = Drivers(protocolVersion: DriverCommands.version + 1)
    let process = makeProcess(
      FakeProcessRunner(starter: { command, _ in try drivers.launch(command) }))

    let error = await #expect(throws: CrampetError.self) { try await process.start() }
    #expect(error?.code == .driverProtocolMismatch)
    #expect(await process.state == .stopped)
  }

  @Test func unexpectedExitIsObserved() async throws {
    let drivers = Drivers()
    let process = makeProcess(
      FakeProcessRunner(starter: { command, _ in try drivers.launch(command) }))
    try await process.start()

    drivers.last?.crash(code: 1)
    let clock = ContinuousClock()
    let deadline = clock.now + .seconds(2)
    while await process.state != .exited(1), clock.now < deadline {
      try await Task.sleep(for: .milliseconds(20))
    }
    #expect(await process.state == .exited(1))
    #expect(await process.client == nil)
  }

  @Test func restartLaunchesAFreshDriver() async throws {
    let drivers = Drivers()
    let runner = FakeProcessRunner(starter: { command, _ in try drivers.launch(command) })
    let process = makeProcess(runner)

    let first = try await process.start()
    let second = try await process.restart()
    #expect(first.baseURL != second.baseURL)
    #expect(runner.commands.count == 2)
    #expect(await process.state == .ready)
    #expect(try await second.send(.health).protocolVersion == DriverCommands.version)
    await process.stop()
  }
}

/// Launches `InProcessDriver`s and remembers them.
final class Drivers: Sendable {
  let protocolVersion: Int
  private let launched = Mutex<[InProcessDriver]>([])

  init(protocolVersion: Int = DriverCommands.version) {
    self.protocolVersion = protocolVersion
  }

  var last: InProcessDriver? { launched.withLock { $0.last } }

  func launch(_ command: ProcessCommand) throws -> InProcessDriver {
    let driver = try InProcessDriver(command, protocolVersion: protocolVersion)
    launched.withLock { $0.append(driver) }
    return driver
  }
}

/// Stands in for `xcodebuild test-without-building`: serves health and shutdown on the port and
/// token from `TEST_RUNNER_CRAMPET_DRIVER_PORT` / `_TOKEN`, after a short "cold start".
final class InProcessDriver: RunningProcess {
  private final class Record: Sendable {
    let shutdowns = Mutex(0)
    let signals = Mutex<[Int32]>([])
  }

  let exit: ExitSignal
  private let server: HTTPServer
  private let record: Record

  init(_ command: ProcessCommand, protocolVersion: Int) throws {
    let environment = command.environment
    let port = try #require(
      environment["TEST_RUNNER_\(DriverEnvironment.port)"].flatMap(UInt16.init))
    let token = environment["TEST_RUNNER_\(DriverEnvironment.token)"]
    let exit = ExitSignal()
    let record = Record()
    let server = HTTPServer(port: port) { request in
      await Self.respond(to: request, token: token, protocolVersion: protocolVersion) {
        record.shutdowns.withLock { $0 += 1 }
        return exit
      }
    }
    self.exit = exit
    self.record = record
    self.server = server
    Task {
      try? await Task.sleep(for: .milliseconds(150))  // cold start
      try? await server.start()
    }
  }

  var shutdowns: Int { record.shutdowns.withLock { $0 } }
  var signals: [Int32] { record.signals.withLock { $0 } }

  func crash(code: Int32) {
    server.stop()
    exit.finish(code)
  }

  @MainActor
  private static func respond(
    to request: HTTPRequest,
    token: String?,
    protocolVersion: Int,
    onShutdown: @escaping @Sendable () -> ExitSignal
  ) async -> HTTPResponse {
    let router = DriverRouter(token: token)
    router.handle(.health) { [unowned router] _ in
      HealthInfo(
        protocolVersion: protocolVersion, driverVersion: "test", platform: .ios,
        osVersion: "27.0", deviceName: "In-process driver", uptimeMs: 0,
        supportedCommands: router.supportedCommands)
    }
    router.handle(.shutdown) { _ in
      let exit = onShutdown()
      Task {
        try? await Task.sleep(for: .milliseconds(50))
        exit.finish(0)
      }
      return EmptyPayload()
    }
    return await router.respond(to: request)
  }

  var processIdentifier: Int32 { 4242 }
  var isRunning: Bool { exit.code == nil }

  func interrupt() { signal(SIGINT) }
  func terminate() { signal(SIGTERM) }
  func kill() { signal(SIGKILL) }

  func waitForExit() async -> Int32 { await exit.wait() }
  func waitForExit(timeout: Duration) async -> Int32? {
    await exit.wait(timeout: timeout, cancellable: false)
  }

  private func signal(_ number: Int32) {
    guard isRunning else { return }
    record.signals.withLock { $0.append(number) }
    server.stop()
    exit.finish(128 + number)
  }
}
