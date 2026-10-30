import CrampetAgents
import CrampetDevice
import CrampetDeviceIOS
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS
@testable import CrampetEngine

/// `doctor`'s checks against a fake probe: each one passing, and each one failing.
struct DoctorTests {
  typealias Item = DoctorReport.Check.Item

  @Test func everythingPasses() async throws {
    let report = await Doctor(probe: FakeProbe()).report()
    #expect(report.checks.map(\.item) == Item.allCases)
    #expect(report.checks.allSatisfy { $0.status == .passed && $0.hint == nil })
    #expect(report.canRun && report.allPassed && !report.hasWarnings)
    #expect(report[.xcode].summary == "Xcode 27.0 (27A266a)")
    #expect(report[.simulators].summary == "3 available: iOS 26.4 (1), iOS 27.0 (2)")
    #expect(
      report[.driverLocation].summary == """
        /Users/me/crampet: the checkout crampet was built in (no CRAMPET_DRIVER_SOURCES, none \
        installed next to crampet)
        """)
    #expect(report[.driver].summary == "Built for this Xcode (cached)")
    #expect(report[.claudeCode].summary == "2.1.289 at /usr/local/bin/claude")
    #expect(report[.agentSignIn].summary == "The Anthropic API key works")
  }

  @Test func theChecksStreamAsTheyFinish() async throws {
    var checks: [DoctorReport.Check] = []
    for await check in Doctor(probe: FakeProbe()).checks() { checks.append(check) }

    #expect(checks.count == Item.allCases.count)
    let expected = await Doctor(probe: FakeProbe()).report()
    #expect(DoctorReport(unordered: checks) == expected)
  }

  @Test func aRunCollectsItsChecksInOrder() async throws {
    let run = DoctorRun(checks: Doctor(probe: FakeProbe()).checks())

    let report = await run.report()

    #expect(report.checks.map(\.item) == Item.allCases)
    #expect(report == (await Doctor(probe: FakeProbe()).report()))
  }

  @Test func skippedChecksAreStreamedToo() async throws {
    var probe = FakeProbe()
    probe.xcode = .failure(CrampetError(code: .toolchainMissing, message: "No Xcode"))

    var checks: [DoctorReport.Check] = []
    for await check in Doctor(probe: probe).checks() { checks.append(check) }

    #expect(checks.count == Item.allCases.count)
    #expect(checks.first { $0.item == .simulators }?.status == .skipped)
    #expect(checks.first { $0.item == .driver }?.status == .skipped)
  }

  @Test func theVerdictSeparatesRunsFromAgents() async throws {
    var probe = FakeProbe()
    #expect(await Doctor(probe: probe).report().verdict == .ready)

    probe.claudeCode = .failure(CrampetError(code: .agentBackendUnavailable, message: "No claude"))
    #expect(await Doctor(probe: probe).report().verdict == .readyForRuns)

    probe.xcode = .failure(CrampetError(code: .toolchainMissing, message: "No Xcode"))
    #expect(await Doctor(probe: probe).report().verdict == .notReady)
  }

  @Test func noXcodeSkipsWhatNeedsIt() async throws {
    var probe = FakeProbe()
    probe.xcode = .failure(
      CrampetError(code: .toolchainMissing, message: "xcode-select: error", hint: "Install Xcode"))
    let report = await Doctor(probe: probe).report()
    #expect(report[.xcode].status == .failed)
    #expect(report[.xcode].hint == "Install Xcode")
    #expect(report[.simulators].status == .skipped)
    #expect(report[.driver].status == .skipped)
    #expect(report[.driver].summary == "Needs Xcode")
    #expect(report[.driverLocation].status == .passed, "needs no Xcode")
    #expect(report[.agentSignIn].status == .passed)
    #expect(!report.canRun)
  }

  @Test func anOldXcodeFails() async throws {
    var probe = FakeProbe()
    probe.xcode = .success(
      Xcode(developerDirectory: URL(filePath: "/x"), version: "26.4", buildVersion: "26E100"))
    let report = await Doctor(probe: probe).report()
    #expect(report[.xcode].status == .failed)
    #expect(report[.xcode].summary.contains("too old"))
    #expect(report[.xcode].hint?.contains("Install Xcode 27") == true)
    #expect(report[.driver].status == .passed)
    #expect(!report.canRun)
  }

  @Test func noAvailableSimulatorFails() async throws {
    var probe = FakeProbe()
    probe.simulators = .failure(
      CrampetError(
        code: .deviceNotFound, message: "No iOS simulator is available",
        hint: "Install an iOS runtime"))
    let report = await Doctor(probe: probe).report()
    #expect(report[.simulators].status == .failed)
    #expect(report[.simulators].summary == "No iOS simulator is available")
    #expect(report[.simulators].hint == "Install an iOS runtime")
    #expect(!report.canRun)
  }

  @Test func anErrorThatIsntACrampetErrorShowsItsDescription() async throws {
    struct Odd: Error, CustomStringConvertible { var description: String { "odd" } }
    var probe = FakeProbe()
    probe.simulators = .failure(Odd())
    let report = await Doctor(probe: probe).report()
    #expect(report[.simulators].status == .failed)
    #expect(report[.simulators].summary == "odd")
  }

  @Test func aDriverThatDoesntBuildFails() async throws {
    var probe = FakeProbe()
    probe.driverWasCached = .failure(
      CrampetError(
        code: .buildFailed, message: "Building CrampetDriver failed", hint: "Full log: /x.log"))
    let report = await Doctor(probe: probe).report()
    #expect(report[.driver].status == .failed)
    #expect(report[.driver].hint == "Full log: /x.log")
    #expect(!report.canRun)
  }

  @Test func noDriverSourcesFailAndSkipTheBuild() async throws {
    var probe = FakeProbe()
    probe.sources = .failure(
      CrampetError(
        code: .buildFailed, message: "CrampetDriver's sources aren't in any of: /x",
        hint: "Set CRAMPET_DRIVER_SOURCES to a Crampet checkout"))
    let report = await Doctor(probe: probe).report()
    #expect(report[.driverLocation].status == .failed)
    #expect(report[.driverLocation].hint == "Set CRAMPET_DRIVER_SOURCES to a Crampet checkout")
    #expect(report[.driver].status == .skipped)
    #expect(report[.driver].summary == "Needs Driver location")
    #expect(!report.canRun)
  }

  @Test func aDriverLocationFromTheEnvironmentSaysSo() async throws {
    var probe = FakeProbe()
    probe.sources = .success(
      DriverBuild.Sources(root: URL(filePath: "/src/crampet"), origin: .environment))
    let report = await Doctor(probe: probe).report()
    #expect(report[.driverLocation].summary == "/src/crampet: set by CRAMPET_DRIVER_SOURCES")
  }

  @Test func anInstallsBuiltDriverSaysSo() async throws {
    var probe = FakeProbe()
    probe.sources = .success(.installed)
    let report = await Doctor(probe: probe).report()
    #expect(
      report[.driverLocation].summary == """
        /opt/homebrew/Cellar/crampet/0.1.0/share/crampet/driver: built driver installed next to \
        crampet, in ../share/crampet/driver
        """)
    #expect(report[.driver].status == .passed)
    #expect(report[.driver].summary == "Built with Xcode 27.0 (27A266a), the selected one")
  }

  /// It may still run, so doctor diagnoses (D55) without failing: runs aren't blocked.
  @Test func aBuiltDriverFromAnotherXcodeWarns() async throws {
    var probe = FakeProbe()
    probe.sources = .success(.installed)
    probe.builtWith = .success(.init(version: "27.1", buildVersion: "27B5035e"))
    let report = await Doctor(probe: probe).report()
    #expect(report[.driver].status == .warned)
    #expect(
      report[.driver].summary
        == "Built with Xcode 27.1 (27B5035e), but Xcode 27.0 (27A266a) is selected")
    #expect(report[.driver].hint?.contains("CRAMPET_DRIVER_SOURCES") == true)
    #expect(report.canRun && report.allPassed && report.hasWarnings)
  }

  @Test func aBuiltDriverThatDoesntSayWhichXcodeFails() async throws {
    var probe = FakeProbe()
    probe.sources = .success(.installed)
    probe.builtWith = .failure(
      CrampetError(
        code: .buildFailed, message: "Info.plist doesn't say", hint: "Reinstall crampet"))
    let report = await Doctor(probe: probe).report()
    #expect(report[.driver].status == .failed)
    #expect(report[.driver].hint == "Reinstall crampet")
    #expect(!report.canRun)
  }

  @Test func aFreshDriverBuildSaysHowLongItTook() async throws {
    var probe = FakeProbe()
    probe.driverWasCached = .success(false)
    let report = await Doctor(probe: probe).report()
    #expect(report[.driver].summary.hasPrefix("Built for this Xcode in "))
  }

  /// Agents aren't needed for runs (boundary 4): their checks fail without stopping them.
  @Test func noClaudeCodeFailsOnlyAgents() async throws {
    var probe = FakeProbe()
    probe.claudeCode = .failure(
      CrampetError(
        code: .agentBackendUnavailable, message: "`claude` isn't on PATH",
        hint: "Install Claude Code"))
    let report = await Doctor(probe: probe).report()
    #expect(report[.claudeCode].status == .failed)
    #expect(report[.claudeCode].item.requirement == .agents)
    #expect(report[.agentSignIn].status == .skipped)
    #expect(report.canRun)
    #expect(!report.allPassed)
  }

  @Test func aSignInThatDoesntAnswerFailsOnlyAgents() async throws {
    var probe = FakeProbe()
    probe.signIn = .failure(
      CrampetError(
        code: .agentBackendUnavailable, message: "Not logged in",
        hint: "Sign in again with `claude auth login`"))
    let report = await Doctor(probe: probe).report()
    #expect(report[.agentSignIn].status == .failed)
    #expect(report[.agentSignIn].hint == "Sign in again with `claude auth login`")
    #expect(report.canRun)
    #expect(!report.allPassed)
  }

  @Test func aClaudeLoginNamesItsAccountAndDirectory() async throws {
    var probe = FakeProbe()
    let login = ClaudeCodeCLI.LoginStatus(
      isLoggedIn: true, method: .claudeAI, email: "me@example.com", plan: .init(rawValue: "max"))
    probe.signIn = .success(.claudeLogin(login, configDirectory: nil))
    #expect(
      await Doctor(probe: probe).report()[.agentSignIn].summary
        == "The Claude login (me@example.com, Claude Max) in ~/.claude works")

    probe.signIn = .success(
      .claudeLogin(
        login, configDirectory: URL(filePath: "/tmp/agents", directoryHint: .isDirectory)))
    #expect(
      await Doctor(probe: probe).report()[.agentSignIn].summary.hasSuffix("in /tmp/agents/ works"))
  }

  @Test func aCloudProviderIsNamed() async throws {
    var probe = FakeProbe()
    probe.signIn = .success(.cloudProvider(.bedrock))
    #expect(await Doctor(probe: probe).report()[.agentSignIn].summary == "Amazon Bedrock works")
  }

  /// Doctor reports the sources and the cache a run builds from (D55).
  @Test func doctorAndRunsShareTheDriverCacheAndSources() throws {
    let configuration = EngineConfiguration(
      store: URL(filePath: "/tmp/crampet-store"),
      environment: ["CRAMPET_DRIVER_SOURCES": "/src/crampet", "SECRET_PASSWORD": "hunter2"])
    let launcher = try #require(
      Engine.Adapters.live(configuration).platforms[.ios]?.drivers as? XCUITestDriverLauncher)
    #expect(launcher.cacheRoot == configuration.driverCache)
    #expect(launcher.sourcesOverride == ["CRAMPET_DRIVER_SOURCES": "/src/crampet"])
    let probe = Engine(configuration: configuration).hostProbe
    #expect(probe.driverCache == configuration.driverCache)
    #expect(probe.environment == configuration.environment)
  }

  @Test func engineDescriptionsLeaveTheEnvironmentOut() {
    let engine = Engine(
      configuration: EngineConfiguration(environment: ["ANTHROPIC_API_KEY": "sk-secret"]))
    #expect(!"\(engine)".contains("sk-secret"))
    #expect(!String(reflecting: engine).contains("sk-secret"))
  }
}

extension DoctorReport {
  fileprivate subscript(item: Check.Item) -> Check {
    checks.first { $0.item == item }!
  }
}

/// Answers every probe from its properties, passing by default.
private struct FakeProbe: DoctorProbe {
  var xcode: Result<Xcode, any Error> = .success(
    Xcode(
      developerDirectory: URL(filePath: "/Applications/Xcode.app/Contents/Developer"),
      version: "27.0", buildVersion: "27A266a"))
  var simulators: Result<[DeviceInfo], any Error> = .success([
    simulator(), simulator(), simulator(osVersion: "26.4"),
  ])
  var sources: Result<DriverBuild.Sources, any Error> = .success(
    DriverBuild.Sources(root: URL(filePath: "/Users/me/crampet"), origin: .checkout))
  var driverWasCached: Result<Bool, any Error> = .success(true)
  var builtWith: Result<DriverProducts.BuiltWith, any Error> = .success(
    .init(version: "27.0", buildVersion: "27A266a"))
  var claudeCode: Result<ClaudeCodeInstall, any Error> = .success(
    ClaudeCodeInstall(executable: URL(filePath: "/usr/local/bin/claude"), version: "2.1.289"))
  var signIn: Result<WorkingSignIn, any Error> = .success(.apiKey)

  static func simulator(osVersion: String = "27.0") -> DeviceInfo {
    DeviceInfo(
      id: DeviceID(UUID().uuidString), name: "iPhone 17", osName: "iOS",
      osVersion: OSVersion(osVersion)!, state: .shutdown)
  }

  func xcode() async throws -> Xcode { try xcode.get() }
  func simulators() async throws -> [DeviceInfo] { try simulators.get() }
  func driverLocation() throws -> DriverBuild.Sources { try sources.get() }
  func buildDriver(from sources: DriverBuild.Sources, with xcode: Xcode) async throws -> Bool {
    try driverWasCached.get()
  }
  func xcode(thatBuilt products: DriverProducts) throws -> DriverProducts.BuiltWith {
    try builtWith.get()
  }
  func claudeCode() async throws -> ClaudeCodeInstall { try claudeCode.get() }
  func checkSignIn() async throws -> WorkingSignIn { try signIn.get() }
}

extension DriverBuild.Sources {
  fileprivate static let installed: Self = {
    let root = URL(filePath: "/opt/homebrew/Cellar/crampet/0.1.0/share/crampet/driver")
    return Self(
      root: root, origin: .share,
      products: DriverProducts(xctestrun: root.appending(path: "CrampetDriver.xctestrun")))
  }()
}
