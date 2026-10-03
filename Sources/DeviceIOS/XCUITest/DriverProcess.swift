import CrampetDevice
import CrampetDriver
import CrampetPrimitives
import CrampetProcesses
import Foundation

/// Launches and supervises one CrampetDriver on one simulator.
///
/// `start()` picks a free loopback port and a random token, runs
/// `xcodebuild test-without-building -xctestrun … -only-testing:…/testServe` with them in
/// `TEST_RUNNER_CRAMPET_DRIVER_PORT` / `_TOKEN` (xcodebuild strips the prefix and hands the rest to
/// the test runner), writes xcodebuild's output to `log`, and polls `health` until the driver
/// answers. The process is watched for exit: `state` becomes `.exited(code)` if it dies on its own.
///
/// The simulator must be booted. Calls are serialised by the actor, but `start()` and `stop()`
/// suspend, so callers shouldn't race them against each other.
public actor DriverProcess<Runner: ProcessRunning> {
  public enum State: Hashable, Sendable {
    case idle
    case starting
    case ready
    /// The driver exited without being asked to (exit code, or 128 + signal).
    case exited(Int32)
    case stopped
  }

  public nonisolated let xctestrun: URL
  public nonisolated let device: DeviceID
  public nonisolated let log: URL
  public nonisolated let startTimeout: Duration
  private let runner: Runner
  private let pollInterval: Duration

  public private(set) var state = State.idle
  /// A client for the running driver; `nil` unless `state == .ready`.
  public private(set) var client: DriverClient?
  /// What the driver answered to `health` when it became ready (including its
  /// `supportedCommands`); `nil` unless `state == .ready`.
  public private(set) var health: HealthInfo?

  private var child: (any RunningProcess)?
  private var generation = 0
  private var startTask: Task<DriverClient, any Error>?

  /// The cold start of the spike was 9–12 s (XCTest boots the runner app), hence 60 s.
  public init(
    xctestrun: URL,
    device: DeviceID,
    log: URL,
    runner: Runner,
    startTimeout: Duration = .seconds(60),
    pollInterval: Duration = .milliseconds(250)
  ) {
    self.xctestrun = xctestrun
    self.device = device
    self.log = log
    self.runner = runner
    self.startTimeout = startTimeout
    self.pollInterval = pollInterval
  }

  /// Starts the driver (or joins a start in progress) and returns a client once `health` answers
  /// with this host's protocol version. Returns the current client when already ready.
  ///
  /// - Throws: `DRIVER_START_FAILED` when the process exits early or doesn't become healthy within
  ///   `startTimeout` (the hint has the log path and tail), `DRIVER_PROTOCOL_MISMATCH` for a driver
  ///   speaking another protocol version, `CancellationError`.
  @discardableResult
  public func start() async throws -> DriverClient {
    if state == .ready, let client { return client }
    let task = startTask ?? Task { try await self.launch() }
    startTask = task
    defer { startTask = nil }
    return try await withTaskCancellationHandler {
      try await task.value
    } onCancel: {
      task.cancel()
    }
  }

  /// Asks the driver to shut down (`/v1/shutdown`), then escalates SIGINT → SIGTERM → SIGKILL if
  /// the process is still alive. Cancels a start in progress. Always ends in `.stopped`.
  public func stop() async {
    if let startTask {
      startTask.cancel()
      _ = try? await startTask.value
    }
    state = .stopped
    let (child, client) = (self.child, self.client)
    self.child = nil
    self.client = nil
    health = nil
    guard let child, child.isRunning else { return }

    if let client {
      _ = try? await client.send(.shutdown, timeout: .seconds(5))
      if await child.waitForExit(timeout: .seconds(15)) != nil { return }
    }
    await child.stopEscalating()
  }

  /// `stop()` then `start()`.
  @discardableResult
  public func restart() async throws -> DriverClient {
    await stop()
    return try await start()
  }

  // MARK: Launching

  private func launch() async throws -> DriverClient {
    generation += 1
    let generation = generation
    state = .starting
    client = nil
    health = nil

    let port = try LoopbackPort.free()
    let token = Self.randomToken()
    let command = ProcessCommand.xcrun(
      [
        "xcodebuild", "test-without-building",
        "-xctestrun", xctestrun.path,
        "-destination", "id=\(device.rawValue)",
        "-only-testing:CrampetDriverUITests/CrampetDriverUITests/testServe",
      ],
      environment: [
        "TEST_RUNNER_\(DriverEnvironment.port)": String(port),
        "TEST_RUNNER_\(DriverEnvironment.token)": token,
      ]
    )
    try FileManager.default.createDirectory(
      at: log.deletingLastPathComponent(), withIntermediateDirectories: true)
    let child = try await runner.start(command, output: log)
    self.child = child
    Task { [weak self] in
      let code = await child.waitForExit()
      await self?.childExited(code, generation: generation)
    }

    let client = DriverClient(port: port, token: token)
    do {
      let health = try await waitUntilHealthy(client, child)
      guard health.protocolVersion == DriverCommands.version else {
        throw CrampetError(
          code: .driverProtocolMismatch,
          message: "The driver speaks protocol v\(health.protocolVersion); this host needs "
            + "v\(DriverCommands.version)",
          hint: "Rebuild CrampetDriver from the same sources as this Crampet."
        )
      }
      state = .ready
      self.client = client
      self.health = health
      return client
    } catch {
      if child.isRunning {
        state = .stopped
        await child.stopEscalating()
      }
      if self.generation == generation { self.child = nil }
      throw error
    }
  }

  private func waitUntilHealthy(_ client: DriverClient, _ child: some RunningProcess) async throws
    -> HealthInfo
  {
    let deadline = ContinuousClock.now + startTimeout
    var lastError: (any Error)?
    while true {
      try Task.checkCancellation()
      if !child.isRunning {
        let code = await child.waitForExit()
        throw CrampetError(
          code: .driverStartFailed,
          message: "The driver exited with status \(code) before it became healthy",
          hint: logHint()
        )
      }
      do {
        return try await client.send(.health, timeout: .seconds(2))
      } catch is CancellationError {
        throw CancellationError()
      } catch let error as CrampetError where error.code == .driverProtocolMismatch {
        throw error
      } catch {
        lastError = error
      }
      guard ContinuousClock.now < deadline else {
        throw CrampetError(
          code: .driverStartFailed,
          message: "The driver didn't become healthy within \(startTimeout)"
            + (lastError.map { " (last error: \($0))" } ?? ""),
          hint: logHint()
        )
      }
      try await Task.sleep(for: pollInterval)
    }
  }

  private func childExited(_ code: Int32, generation: Int) {
    guard generation == self.generation else { return }
    child = nil
    client = nil
    health = nil
    if state != .stopped { state = .exited(code) }
  }

  // MARK: Helpers

  private func logHint() -> String {
    let data = (try? Data(contentsOf: log)) ?? Data()
    let tail = String(decoding: data.suffix(4000), as: UTF8.self)
      .split(whereSeparator: \.isNewline).suffix(15).joined(separator: "\n")
    return "Driver log: \(log.path)" + (tail.isEmpty ? "" : "\n\(tail)")
  }

  private static func randomToken() -> String {
    var generator = SystemRandomNumberGenerator()
    return (0..<4).map { _ in String(generator.next() as UInt64, radix: 16) }.joined()
  }
}

extension DriverProcess where Runner == ProcessRunner {
  public init(
    xctestrun: URL,
    device: DeviceID,
    log: URL,
    startTimeout: Duration = .seconds(60),
    pollInterval: Duration = .milliseconds(250)
  ) {
    self.init(
      xctestrun: xctestrun, device: device, log: log, runner: ProcessRunner(),
      startTimeout: startTimeout, pollInterval: pollInterval)
  }
}

extension RunningProcess {
  /// SIGINT (lets xcodebuild wind the test run down), then SIGTERM, then SIGKILL; returns once the
  /// process has exited.
  fileprivate func stopEscalating() async {
    interrupt()
    if await waitForExit(timeout: .seconds(10)) != nil { return }
    terminate()
    if await waitForExit(timeout: .seconds(5)) != nil { return }
    kill()
    _ = await waitForExit()
  }
}

/// Free TCP ports on 127.0.0.1.
enum LoopbackPort {
  /// Asks the kernel for an ephemeral port by binding port 0, then releases it. Another process
  /// could take it in between; the driver start then fails and can be retried.
  static func free() throws -> UInt16 {
    let fd = socket(AF_INET, SOCK_STREAM, 0)
    guard fd >= 0 else { throw error("socket") }
    defer { close(fd) }

    var address = sockaddr_in()
    address.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
    address.sin_family = sa_family_t(AF_INET)
    address.sin_addr.s_addr = inet_addr("127.0.0.1")
    address.sin_port = 0
    var length = socklen_t(MemoryLayout<sockaddr_in>.size)
    let bound = withUnsafeMutablePointer(to: &address) { pointer in
      pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { address in
        bind(fd, address, length) == 0 && getsockname(fd, address, &length) == 0
      }
    }
    guard bound else { throw error("bind") }
    return UInt16(bigEndian: address.sin_port)
  }

  private static func error(_ call: String) -> CrampetError {
    CrampetError(
      code: .internal,
      message: "Can't find a free loopback port: \(call) failed (errno \(errno))")
  }
}
