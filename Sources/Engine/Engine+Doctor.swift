import CrampetAgents
import CrampetDevice
import CrampetDeviceIOS
import CrampetPrimitives
import Foundation

// `doctor`: whether this Mac has what Crampet needs. The adapters that own each tool do the
// probing and say what's wrong (DeviceIOS for Xcode, simctl and the driver build, Agents for
// `claude`); this file only runs the checks and decides what's skipped.

extension Engine {
  /// Checks Xcode, the simulators, where CrampetDriver's sources are and its build, the `claude`
  /// CLI and the agents' sign-in. Builds the driver if the cache doesn't have it yet (about 20 s),
  /// and sends Claude one minimal request.
  @concurrent
  public nonisolated func doctor() async -> DoctorReport {
    await Doctor(probe: hostProbe).report()
  }

  /// The real tools, with the environment and the driver cache runs use (`Adapters.live`).
  nonisolated var hostProbe: HostProbe {
    HostProbe(environment: environment, driverCache: configuration.driverCache)
  }
}

/// What `doctor` asks this Mac's tools; faked in tests.
protocol DoctorProbe: Sendable {
  /// - Throws: `TOOLCHAIN_MISSING` when there's no Xcode.
  func xcode() async throws -> Xcode
  /// The iOS simulators that can boot.
  ///
  /// - Throws: `DEVICE_NOT_FOUND` when there's none.
  func simulators() async throws -> [DeviceInfo]
  /// - Throws: As `DriverBuild.locateSources()`.
  func driverSources() throws -> DriverBuild.Sources
  /// Builds the driver unless the cache has it.
  ///
  /// - Returns: Whether the cache had it.
  /// - Throws: `BUILD_FAILED` when the build fails.
  func buildDriver(from sources: DriverBuild.Sources, with xcode: Xcode) async throws -> Bool
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when `claude` isn't found or doesn't run.
  func claudeCode() async throws -> ClaudeCodeInstall
  /// Sends `claude` a real request with the authentication a run would use.
  ///
  /// - Returns: For a Claude login, what `claude auth status` reported; `nil` for an API key.
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` with what to do when it doesn't answer.
  func checkSignIn() async throws -> ClaudeCodeCLI.LoginStatus?
}

/// The `claude` CLI that agents would run.
struct ClaudeCodeInstall: Sendable, Hashable {
  let executable: URL
  /// e.g. `2.1.289`.
  let version: String
}

/// Runs the checks and turns what the probe found into a report.
struct Doctor: Sendable {
  let probe: any DoctorProbe

  /// The agent checks and the simulators start at once; the driver build waits for Xcode and its
  /// sources. Without Xcode neither it nor the simulators are checked; the sources still are.
  func report() async -> DoctorReport {
    async let agents = agentChecks()
    async let simulators = simulatorsCheck()
    let sources = Result { try probe.driverSources() }
    let xcode: Result<Xcode, any Error>
    do {
      xcode = .success(try await probe.xcode())
    } catch {
      xcode = .failure(error)
    }
    async let driver = driverCheck(from: sources, with: xcode)
    let simulatorsCheck =
      if case .success = xcode { await simulators } else {
        Item.simulators.skipped(needing: .xcode)
      }
    return DoctorReport(
      checks: [xcodeCheck(xcode), simulatorsCheck, driverSourcesCheck(sources), await driver]
        + (await agents))
  }

  private typealias Item = DoctorReport.Check.Item

  private func xcodeCheck(_ found: Result<Xcode, any Error>) -> DoctorReport.Check {
    let xcode: Xcode
    do {
      xcode = try found.get()
      try xcode.checkSupported()
    } catch {
      return Item.xcode.failed(error)
    }
    return .init(
      item: .xcode, status: .passed, summary: "Xcode \(xcode.version) (\(xcode.buildVersion))")
  }

  private func simulatorsCheck() async -> DoctorReport.Check {
    let simulators: [DeviceInfo]
    do {
      simulators = try await probe.simulators()
    } catch {
      return Item.simulators.failed(error)
    }
    let runtimes = Dictionary(grouping: simulators) { "\($0.osName) \($0.osVersion)" }
      .sorted { $0.key < $1.key }.map { "\($0.key) (\($0.value.count))" }
    return .init(
      item: .simulators, status: .passed,
      summary: "\(simulators.count) available: " + runtimes.joined(separator: ", "))
  }

  private func driverSourcesCheck(
    _ sources: Result<DriverBuild.Sources, any Error>
  ) -> DoctorReport.Check {
    switch sources {
    case .success(let sources):
      .init(
        item: .driverSources, status: .passed,
        summary: "\(sources.root.path): \(sources.origin.reason)")
    case .failure(let error): Item.driverSources.failed(error)
    }
  }

  private func driverCheck(
    from sources: Result<DriverBuild.Sources, any Error>, with xcode: Result<Xcode, any Error>
  ) async -> DoctorReport.Check {
    guard case .success(let xcode) = xcode else { return Item.driver.skipped(needing: .xcode) }
    guard case .success(let sources) = sources else {
      return Item.driver.skipped(needing: .driverSources)
    }
    let start = ContinuousClock.now
    let wasCached: Bool
    do {
      wasCached = try await probe.buildDriver(from: sources, with: xcode)
    } catch {
      return Item.driver.failed(error)
    }
    let elapsed = (ContinuousClock.now - start).formatted(
      .units(allowed: [.seconds], width: .narrow))
    return .init(
      item: .driver, status: .passed,
      summary: wasCached ? "Built for this Xcode (cached)" : "Built for this Xcode in \(elapsed)")
  }

  /// Claude Code, then the sign-in, which needs it.
  private func agentChecks() async -> [DoctorReport.Check] {
    let claude: ClaudeCodeInstall
    do {
      claude = try await probe.claudeCode()
    } catch {
      return [Item.claudeCode.failed(error), Item.agentSignIn.skipped(needing: .claudeCode)]
    }
    let installed = DoctorReport.Check(
      item: .claudeCode, status: .passed,
      summary: "\(claude.version) at \(claude.executable.path(percentEncoded: false))")
    let login: ClaudeCodeCLI.LoginStatus?
    do {
      login = try await probe.checkSignIn()
    } catch {
      return [installed, Item.agentSignIn.failed(error)]
    }
    let summary =
      if let login {
        """
        The Claude login (\(login.method?.rawValue ?? "unknown method")) in Crampet's config \
        directory works
        """
      } else {
        "ANTHROPIC_API_KEY works"
      }
    return [installed, .init(item: .agentSignIn, status: .passed, summary: summary)]
  }
}

extension DoctorReport.Check.Item {
  /// Failed with `error`'s message and hint (a `CrampetError`'s, else its description).
  fileprivate func failed(_ error: any Error) -> DoctorReport.Check {
    let crampet = error as? CrampetError
    return .init(
      item: self, status: .failed, summary: crampet?.message ?? "\(error)", hint: crampet?.hint)
  }

  fileprivate func skipped(needing item: Self) -> DoctorReport.Check {
    .init(item: self, status: .skipped, summary: "Needs \(item.title)")
  }
}

extension DriverBuild.Sources.Origin {
  /// Why the sources are there, after their path.
  fileprivate var reason: String {
    switch self {
    case .environment: "set by \(DriverBuild.sourcesVariable)"
    case .share: "installed next to crampet, in ../share/crampet/driver"
    case .appResources: "in the app bundle, ../Resources/driver"
    case .checkout:
      """
      the checkout crampet was built in (no \(DriverBuild.sourcesVariable), none installed next \
      to crampet)
      """
    }
  }
}

/// The real tools, through their adapters.
struct HostProbe: DoctorProbe {
  /// The process environment: where `claude` is (`PATH`), the API key and
  /// `CRAMPET_DRIVER_SOURCES`.
  let environment: [String: String]
  /// The cache runs build into, so a build here is one they find.
  let driverCache: URL

  func xcode() async throws -> Xcode {
    try await Xcode.current()
  }

  func simulators() async throws -> [DeviceInfo] {
    try await SimctlLifecycle().available()
  }

  func driverSources() throws -> DriverBuild.Sources {
    try DriverBuild.locateSources(environment: environment)
  }

  func buildDriver(from sources: DriverBuild.Sources, with xcode: Xcode) async throws -> Bool {
    try await DriverBuild(sourceRoot: sources.root, cacheRoot: driverCache).build(xcode: xcode)
      .wasCached
  }

  func claudeCode() async throws -> ClaudeCodeInstall {
    let configuration = try ClaudeCodeCLI.Configuration(environment: environment)
    let version = try await ClaudeCodeCLI(configuration: configuration, environment: environment)
      .version()
    return ClaudeCodeInstall(executable: configuration.executable, version: version)
  }

  func checkSignIn() async throws -> ClaudeCodeCLI.LoginStatus? {
    try await ClaudeCodeCLI(
      configuration: ClaudeCodeCLI.Configuration(environment: environment),
      environment: environment
    ).checkAuthentication()
  }
}
