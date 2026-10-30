import CrampetAgents
import CrampetDevice
import CrampetDeviceIOS
import CrampetPrimitives
import Foundation

// `doctor`: whether this Mac has what Crampet needs. The adapters that own each tool do the
// probing and say what's wrong (DeviceIOS for Xcode, simctl and the driver build, Agents for
// `claude`); this file only runs the checks and decides what's skipped.

extension Engine {
  /// Checks Xcode, the simulators, where CrampetDriver is and its build, the `claude` CLI and the
  /// agents' sign-in. Builds the driver from sources if the cache doesn't have it yet (about 20 s),
  /// checks an install's built driver against the selected Xcode, and sends Claude one minimal
  /// request.
  ///
  /// The checks start at once: follow them as they finish with `checks()`, or wait for all of
  /// them with `report()`.
  public nonisolated func doctor() -> DoctorRun {
    DoctorRun(checks: Doctor(probe: hostProbe).checks())
  }

  /// The real tools, with the environment and the driver cache runs use (`Adapters.live`).
  nonisolated var hostProbe: HostProbe {
    HostProbe(environment: environment, driverCache: configuration.driverCache, claude: claudeSetup)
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
  func driverLocation() throws -> DriverBuild.Sources
  /// Builds the driver unless the cache has it.
  ///
  /// - Returns: Whether the cache had it.
  /// - Throws: `BUILD_FAILED` when the build fails.
  func buildDriver(from sources: DriverBuild.Sources, with xcode: Xcode) async throws -> Bool
  /// - Throws: As `DriverProducts.builtWith()`.
  func xcode(thatBuilt products: DriverProducts) throws -> DriverProducts.BuiltWith
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` when `claude` isn't found or doesn't run.
  func claudeCode() async throws -> ClaudeCodeInstall
  /// Sends `claude` a real request with the authentication a run would use.
  ///
  /// - Throws: `AGENT_BACKEND_UNAVAILABLE` with what to do when it doesn't answer.
  func checkSignIn() async throws -> WorkingSignIn
}

/// What the agents' sign-in check found answering.
enum WorkingSignIn: Sendable, Hashable {
  /// What `claude auth status` reported; `nil` directory is the user's own `~/.claude`.
  case claudeLogin(ClaudeCodeCLI.LoginStatus, configDirectory: URL?)
  case apiKey
  case cloudProvider(CloudProvider)

  var summary: String {
    switch self {
    case .claudeLogin(let login, let directory):
      let account = [login.email, login.plan?.title].compactMap { $0 }.joined(separator: ", ")
      let place = directory?.path(percentEncoded: false) ?? "~/.claude"
      return "The Claude login\(account.isEmpty ? "" : " (\(account))") in \(place) works"
    case .apiKey: return "The Anthropic API key works"
    case .cloudProvider(let provider): return "\(provider.title) works"
    }
  }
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

  /// `report(onCheck:)` as a stream of its checks.
  func checks() -> AsyncStream<DoctorReport.Check> {
    AsyncStream { continuation in
      // The checks outlive this call: they run until the stream's consumer is done with it, which
      // `onTermination` turns into a cancellation.
      let run = Task {
        _ = await report { continuation.yield($0) }
        continuation.finish()
      }
      continuation.onTermination = { _ in run.cancel() }
    }
  }

  /// The agent checks and the simulators start at once; the driver check waits for Xcode and the
  /// driver's location. Without Xcode neither it nor the simulators are checked; the location
  /// still is. `onCheck` gets each check as it finishes.
  func report(onCheck: @escaping @Sendable (DoctorReport.Check) -> Void = { _ in }) async
    -> DoctorReport
  {
    async let agents = agentChecks(onCheck: onCheck)
    async let simulators = simulatorsCheck()
    let sources = Result { try probe.driverLocation() }
    let xcode: Result<Xcode, any Error>
    do {
      xcode = .success(try await probe.xcode())
    } catch {
      xcode = .failure(error)
    }
    async let driver = driverCheck(from: sources, with: xcode, onCheck: onCheck)
    let xcodeCheck = xcodeCheck(xcode)
    onCheck(xcodeCheck)
    let driverLocationCheck = driverLocationCheck(sources)
    onCheck(driverLocationCheck)
    let simulatorsCheck =
      if case .success = xcode { await simulators } else {
        Item.simulators.skipped(needing: .xcode)
      }
    onCheck(simulatorsCheck)
    return DoctorReport(
      checks: [xcodeCheck, simulatorsCheck, driverLocationCheck, await driver]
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

  private func driverLocationCheck(
    _ sources: Result<DriverBuild.Sources, any Error>
  ) -> DoctorReport.Check {
    switch sources {
    case .success(let sources):
      .init(
        item: .driverLocation, status: .passed,
        summary: "\(sources.root.path): \(sources.reason)")
    case .failure(let error): Item.driverLocation.failed(error)
    }
  }

  private func driverCheck(
    from sources: Result<DriverBuild.Sources, any Error>, with xcode: Result<Xcode, any Error>,
    onCheck: @Sendable (DoctorReport.Check) -> Void
  ) async -> DoctorReport.Check {
    let check = await driverCheck(from: sources, with: xcode)
    onCheck(check)
    return check
  }

  private func driverCheck(
    from sources: Result<DriverBuild.Sources, any Error>, with xcode: Result<Xcode, any Error>
  ) async -> DoctorReport.Check {
    guard case .success(let xcode) = xcode else { return Item.driver.skipped(needing: .xcode) }
    guard case .success(let sources) = sources else {
      return Item.driver.skipped(needing: .driverLocation)
    }
    if let products = sources.products { return builtDriverCheck(products, with: xcode) }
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

  /// An install's driver is used as it is, so this diagnoses and never rebuilds (D55): the selected
  /// Xcode may not be the one that built it.
  private func builtDriverCheck(_ products: DriverProducts, with xcode: Xcode) -> DoctorReport.Check
  {
    let builtWith: DriverProducts.BuiltWith
    do {
      builtWith = try probe.xcode(thatBuilt: products)
    } catch {
      return Item.driver.failed(error)
    }
    let built = "Xcode \(builtWith.version) (\(builtWith.buildVersion))"
    guard builtWith.buildVersion == xcode.buildVersion else {
      return .init(
        item: .driver, status: .warned,
        summary: """
          Built with \(built), but Xcode \(xcode.version) (\(xcode.buildVersion)) is selected
          """,
        hint: """
          Runs use it anyway, and one that doesn't start fails with its log: whether the driver \
          carries across Xcode versions isn't measured yet. To be sure, select \(built) with \
          `sudo xcode-select -s`, update crampet, or set \(DriverBuild.sourcesVariable) to a \
          Crampet checkout to build the driver with this Xcode
          """)
    }
    return .init(item: .driver, status: .passed, summary: "Built with \(built), the selected one")
  }

  /// Claude Code, then the sign-in, which needs it.
  private func agentChecks(
    onCheck: @Sendable (DoctorReport.Check) -> Void
  ) async -> [DoctorReport.Check] {
    let claude: ClaudeCodeInstall
    do {
      claude = try await probe.claudeCode()
    } catch {
      let checks = [Item.claudeCode.failed(error), Item.agentSignIn.skipped(needing: .claudeCode)]
      checks.forEach(onCheck)
      return checks
    }
    let installed = DoctorReport.Check(
      item: .claudeCode, status: .passed,
      summary: "\(claude.version) at \(claude.executable.path(percentEncoded: false))")
    onCheck(installed)
    let working: WorkingSignIn
    do {
      working = try await probe.checkSignIn()
    } catch {
      let failed = Item.agentSignIn.failed(error)
      onCheck(failed)
      return [installed, failed]
    }
    let signedIn = DoctorReport.Check(
      item: .agentSignIn, status: .passed, summary: working.summary)
    onCheck(signedIn)
    return [installed, signedIn]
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

extension DriverBuild.Sources {
  /// What's there and why, after its path.
  fileprivate var reason: String {
    let form = products == nil ? "sources" : "built driver"
    return switch origin {
    case .environment: "set by \(DriverBuild.sourcesVariable)"
    case .share: "\(form) installed next to crampet, in ../share/crampet/driver"
    case .appResources: "\(form) in the app bundle, ../Resources/driver"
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
  /// The process environment: `PATH`, the API key and `CRAMPET_DRIVER_SOURCES`.
  let environment: [String: String]
  /// The cache runs build into, so a build here is one they find.
  let driverCache: URL
  /// Where `claude` is and how it authenticates: the settings' path and the Keychain's key count.
  let claude: ClaudeSetup

  func xcode() async throws -> Xcode {
    try await Xcode.current()
  }

  func simulators() async throws -> [DeviceInfo] {
    try await SimctlLifecycle().available()
  }

  func driverLocation() throws -> DriverBuild.Sources {
    try DriverBuild.locateSources(environment: environment)
  }

  func buildDriver(from sources: DriverBuild.Sources, with xcode: Xcode) async throws -> Bool {
    try await DriverBuild(sourceRoot: sources.root, cacheRoot: driverCache).build(xcode: xcode)
      .wasCached
  }

  func xcode(thatBuilt products: DriverProducts) throws -> DriverProducts.BuiltWith {
    try products.builtWith()
  }

  func claudeCode() async throws -> ClaudeCodeInstall {
    let cli = try await claude.cli()
    return ClaudeCodeInstall(
      executable: cli.configuration.executable, version: try await cli.version())
  }

  func checkSignIn() async throws -> WorkingSignIn {
    let cli = try await claude.cli()
    if let login = try await cli.checkAuthentication() {
      return .claudeLogin(login, configDirectory: cli.configuration.configDirectory)
    }
    return cli.configuration.authentication.cloudProvider.map(WorkingSignIn.cloudProvider)
      ?? .apiKey
  }
}
