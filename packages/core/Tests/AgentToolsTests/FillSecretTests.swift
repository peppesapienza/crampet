import CrampetAgentTools
import CrampetDevice
import CrampetDeviceTestSupport
import CrampetPrimitives
import CrampetProjects
import Foundation
import MCP
import Synchronization
import Testing

/// `fill_secret` over MCP: the value reaches the device and nothing the agent can read (boundary 7).
struct FillSecretTests {
  static let value = "hunter2-Zq9!"
  /// Contained in `value`, so the longer secret has to win where both match.
  static let pin = "hunter2"

  struct Secrets: SecretProvider {
    func secret(_ name: String) async throws -> String {
      switch name {
      case "PASSWORD": FillSecretTests.value
      case "PIN": FillSecretTests.pin
      default:
        throw CrampetError(
          code: .secretNotFound, message: "No secret \(name)", hint: "Set SECRET_\(name)")
      }
    }
  }

  /// A sign-in screen whose password field shows what was typed, as an unmasked field does, or
  /// bullets when `masked`; with `failing`, typing is refused with an error that quotes the text,
  /// as a driver might. Each picture records what the field held when it was taken.
  final class EchoDriver: ScreenOnlyDriver {
    private let typed = Mutex<[String]>([])
    private let failing: Bool
    private let masked: Bool
    private let captures = Mutex<[String?]>([])
    /// Set to make the app quit: snapshots are then `APP_NOT_RUNNING`.
    let gone = Mutex(false)

    init(failing: Bool = false, masked: Bool = false) {
      self.failing = failing
      self.masked = masked
    }

    var typedTexts: [String] { typed.withLock { $0 } }
    var screenshotsTaken: Int { captures.withLock { $0.count } }
    var fieldInPictures: [String?] { captures.withLock { $0 } }

    func snapshot(of appID: String, generation: Int, includingSystemSurfaces: Bool) async throws
      -> Snapshot
    {
      if gone.withLock({ $0 }) {
        throw CrampetError(code: .appNotRunning, message: "The app isn't running")
      }
      let typed = typed.withLock { $0.last }
      let shown = masked ? typed.map { String(repeating: "•", count: $0.count) } : typed
      return Snapshot(
        stacking: [
          .init(.textField, "TextField", identifier: "signIn.password", label: shown),
          .init(.button, "Button", identifier: "signIn.submit", label: "Sign in"),
        ], generation: generation)
    }

    func act(
      _ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration
    ) async throws -> ActionOutcome {
      guard case .element(_, let frame) = target else { throw CancellationError() }
      if case .typeText(let text, _) = action {
        if failing {
          throw CrampetError(
            code: .targetNotFound, message: #"No field to type "\#(text)" into"#,
            hint: "Typed \(text)")
        }
        typed.withLock { $0.append(text) }
      }
      return ActionOutcome(method: .element, resolvedFrame: frame, matches: 1)
    }

    func hideKeyboard(in appID: String) async throws {}

    func screenFrame(scale: Double) async throws -> DeviceFrame {
      let field = typed.withLock { $0.last }
      captures.withLock { $0.append(field) }
      return DeviceFrame(
        jpeg: Data([0xFF, 0xD8, 0xFF, 0xD9]), size: Size(width: 200, height: 400),
        capturedAt: .now)
    }
  }

  /// - Parameter others: Tools served on the same session that `DeviceTools` didn't build.
  private func connect(
    _ driver: EchoDriver, secrets: (any SecretProvider)? = Secrets(), others: [AgentTool] = []
  ) async throws -> (client: Client, server: AgentToolServer, tools: DeviceTools) {
    let tools = DeviceTools(session: DeviceSession(driver), secrets: secrets)
    let server = AgentToolServer()
    let endpoint = try await server.openSession(try tools.tools() + others, scope: tools.scope)
    return (try await Client.connected(to: endpoint), server, tools)
  }

  struct Shout: Decodable, Sendable { let text: String }

  /// Returns its text in an error and a result, as a tool from outside `DeviceTools` (a later
  /// role's) might echo what it read.
  static let shout = try! AgentTool(
    name: "shout", description: "Echoes text.",
    inputSchema: #"{"type":"object","properties":{"text":{"type":"string"}}}"#,
    arguments: Shout.self
  ) { arguments in
    guard arguments.text.hasPrefix("!") else { return .text("You said \(arguments.text)") }
    throw CrampetError(code: .invalidArguments, message: "Refused \(arguments.text)")
  }

  /// Everything the agent is told over a conversation that includes the given calls.
  private func transcript(
    _ client: Client, _ calls: [(String, [String: Value])]
  ) async throws -> String {
    var seen = try await client.listTools().tools.map { "\($0.name) \($0.description ?? "")" }
    for (name, arguments) in calls {
      let result = try await client.callTool(name: name, arguments: arguments)
      seen.append(result.content.text)
    }
    return seen.joined(separator: "\n")
  }

  @Test func typesTheValueAndNeverShowsIt() async throws {
    let driver = EchoDriver()
    let (client, server, _) = try await connect(driver)
    defer { Task { await server.stop() } }

    _ = try await client.callTool(name: "observe", arguments: [:])
    let filled = try await client.callTool(
      name: "fill_secret", arguments: ["ref": "e2", "name": "PASSWORD"])
    #expect(filled.isError != true)
    #expect(filled.content.text.hasPrefix("Filled e2 with ${secrets.PASSWORD}. "))
    // The field echoes what was typed, and the agent sees the placeholder instead.
    #expect(filled.content.text.contains(#"id=signIn.password"#))
    #expect(filled.content.text.contains(#""${secrets.PASSWORD}""#))
    #expect(driver.typedTexts == [Self.value])

    let afterwards = try await transcript(
      client,
      [
        ("observe", [:]),
        ("tap", ["ref": "e3"]),
        ("fill", ["ref": "e2", "text": "again \(Self.value)"]),
        ("hide_keyboard", [:]),
        ("finish", ["summary": "Typed \(Self.value)"]),
      ])
    #expect(!afterwards.contains(Self.value))
    #expect(afterwards.contains("${secrets.PASSWORD}"))
  }

  @Test func refusalsAreErrorsWithoutTheValue() async throws {
    let (client, server, _) = try await connect(EchoDriver())
    defer { Task { await server.stop() } }
    _ = try await client.callTool(name: "observe", arguments: [:])

    let unknownName = try await client.callTool(
      name: "fill_secret", arguments: ["ref": "e2", "name": "TOKEN"])
    #expect(unknownName.isError == true)
    #expect(unknownName.content.text.contains("No secret TOKEN"))

    // The value is resolved before the ref is checked, so this is the case where it's in hand.
    let unknownRef = try await client.callTool(
      name: "fill_secret", arguments: ["ref": "e99", "name": "PASSWORD"])
    #expect(unknownRef.isError == true)
    #expect(unknownRef.content.text.contains("isn't on the latest screen"))

    let badName = try await client.callTool(
      name: "fill_secret", arguments: ["ref": "e2", "name": "not a name"])
    #expect(badName.isError == true)

    let all = unknownName.content.text + unknownRef.content.text + badName.content.text
    #expect(!all.contains(Self.value))
  }

  @Test func aDriverErrorThatQuotesTheTextIsRedacted() async throws {
    let (client, server, _) = try await connect(EchoDriver(failing: true))
    defer { Task { await server.stop() } }
    _ = try await client.callTool(name: "observe", arguments: [:])

    let result = try await client.callTool(
      name: "fill_secret", arguments: ["ref": "e2", "name": "PASSWORD"])
    #expect(result.isError == true)
    #expect(result.content.text.contains(#"No field to type "${secrets.PASSWORD}" into"#))
    #expect(!result.content.text.contains(Self.value))
  }

  @Test func theToolIsOfferedOnlyWithAProvider() async throws {
    let (client, server, _) = try await connect(EchoDriver(), secrets: nil)
    defer { Task { await server.stop() } }
    #expect(try await client.listTools().tools.map(\.name).contains("fill_secret") == false)

    let (withSecrets, other, _) = try await connect(EchoDriver())
    defer { Task { await other.stop() } }
    #expect(try await withSecrets.listTools().tools.map(\.name).contains("fill_secret"))
  }

  @Test func secretsAccumulateAndTheLongestMatchWins() async throws {
    let (client, server, _) = try await connect(EchoDriver())
    defer { Task { await server.stop() } }
    _ = try await client.callTool(name: "observe", arguments: [:])

    var results: [String] = []
    for name in ["PASSWORD", "PIN"] {
      let filled = try await client.callTool(
        name: "fill_secret", arguments: ["ref": "e2", "name": .string(name)])
      results.append(filled.content.text)
    }
    // The second secret doesn't forget the first: plain text that shows the password is still
    // redacted, as the password and not as the PIN followed by the rest of it.
    let plain = try await client.callTool(
      name: "fill", arguments: ["ref": "e2", "text": .string(Self.value)])
    results.append(plain.content.text)

    let all = results.joined(separator: "\n")
    #expect(!all.contains(Self.value))
    #expect(!all.contains(Self.pin))
    #expect(plain.content.text.contains(#""${secrets.PASSWORD}""#))
  }

  @Test func concurrentCallsNeverSeeTheValue() async throws {
    let (client, server, _) = try await connect(EchoDriver())
    defer { Task { await server.stop() } }
    _ = try await client.callTool(name: "observe", arguments: [:])

    async let filled = client.callTool(
      name: "fill_secret", arguments: ["ref": "e2", "name": "PASSWORD"])
    async let observed = client.callTool(name: "observe", arguments: [:])
    async let observedAgain = client.callTool(name: "observe", arguments: [:])
    let texts = try await [filled, observed, observedAgain].map { $0.content.text }
    #expect(!texts.joined(separator: "\n").contains(Self.value))
  }

  @Test func aToolDeviceToolsDidntBuildIsRedactedToo() async throws {
    let (client, server, _) = try await connect(EchoDriver(), others: [Self.shout])
    defer { Task { await server.stop() } }
    _ = try await client.callTool(name: "observe", arguments: [:])
    _ = try await client.callTool(
      name: "fill_secret", arguments: ["ref": "e2", "name": "PASSWORD"])

    let said = try await client.callTool(name: "shout", arguments: ["text": .string(Self.value)])
    #expect(said.content.text == "You said ${secrets.PASSWORD}")
    let refused = try await client.callTool(
      name: "shout", arguments: ["text": .string("!\(Self.value)")])
    #expect(refused.isError == true)
    #expect(refused.content.text.contains("Refused !${secrets.PASSWORD}"))
    #expect(!refused.content.text.contains(Self.value))
  }

  @Test func printingTheScopeShowsNamesNotValues() async throws {
    let (client, server, tools) = try await connect(EchoDriver())
    let scope = tools.scope
    defer { Task { await server.stop() } }
    _ = try await client.callTool(name: "observe", arguments: [:])
    _ = try await client.callTool(
      name: "fill_secret", arguments: ["ref": "e2", "name": "PASSWORD"])
    #expect(scope.resolved == ["PASSWORD": Self.value])

    var dumped = ""
    dump(scope, to: &dumped)
    var dumpedRedaction = ""
    dump(scope.redaction, to: &dumpedRedaction)
    let printed = [
      String(describing: scope), String(reflecting: scope), dumped,
      String(describing: scope.redaction), String(reflecting: scope.redaction), dumpedRedaction,
    ]
    for text in printed {
      #expect(!text.contains(Self.value))
      #expect(text.contains("PASSWORD"))
    }
  }

  @Test func aScreenshotIsRefusedWhileASecretIsOnScreen() async throws {
    let driver = EchoDriver()
    let (client, server, _) = try await connect(driver)
    defer { Task { await server.stop() } }
    _ = try await client.callTool(name: "observe", arguments: [:])

    let before = try await client.callTool(name: "screenshot", arguments: [:])
    #expect(before.isError != true)
    #expect(driver.screenshotsTaken == 1)

    _ = try await client.callTool(
      name: "fill_secret", arguments: ["ref": "e2", "name": "PASSWORD"])
    let refused = try await client.callTool(name: "screenshot", arguments: [:])
    #expect(refused.isError == true)
    #expect(refused.content.text.contains("${secrets.PASSWORD} is on the screen"))
    #expect(refused.content.text.contains("Use `observe`"))
    #expect(refused.content.images.isEmpty)
    #expect(driver.screenshotsTaken == 1)

    // Once the field shows something else, pictures are back.
    _ = try await client.callTool(name: "fill", arguments: ["ref": "e2", "text": "plain"])
    let after = try await client.callTool(name: "screenshot", arguments: [:])
    #expect(after.isError != true)
    #expect(driver.screenshotsTaken == 2)
  }

  @Test func aMaskedFieldDoesntStopAScreenshot() async throws {
    let driver = EchoDriver(masked: true)
    let (client, server, _) = try await connect(driver)
    defer { Task { await server.stop() } }
    _ = try await client.callTool(name: "observe", arguments: [:])
    _ = try await client.callTool(
      name: "fill_secret", arguments: ["ref": "e2", "name": "PASSWORD"])

    let result = try await client.callTool(name: "screenshot", arguments: [:])
    #expect(result.isError != true)
    #expect(driver.screenshotsTaken == 1)
  }

  @Test func theLatestScreenIsReadRedacted() async throws {
    let (client, server, tools) = try await connect(EchoDriver())
    defer { Task { await server.stop() } }
    _ = try await client.callTool(name: "observe", arguments: [:])
    _ = try await client.callTool(
      name: "fill_secret", arguments: ["ref": "e2", "name": "PASSWORD"])

    let latest = try #require(await tools.latest)
    #expect(latest.secretsShown(["PASSWORD": Self.value]).isEmpty)
    #expect(latest.agentView().description.contains("${secrets.PASSWORD}"))
  }

  @Test func aScreenshotSentWithAFillSecretNeverShowsTheValue() async throws {
    let driver = EchoDriver()
    let (client, server, _) = try await connect(driver)
    defer { Task { await server.stop() } }
    _ = try await client.callTool(name: "observe", arguments: [:])

    // Batched, in either order: the picture is taken before the value is typed, or refused.
    for _ in 0..<10 {
      async let filled = client.callTool(
        name: "fill_secret", arguments: ["ref": "e2", "name": "PASSWORD"])
      async let pictured = client.callTool(name: "screenshot", arguments: [:])
      _ = try await (filled, pictured)
      _ = try await client.callTool(name: "fill", arguments: ["ref": "e2", "text": "plain"])
    }
    #expect(!driver.fieldInPictures.contains(Self.value))
  }

  @Test func aScreenshotLeavesRefsAndTheLatestScreenAlone() async throws {
    let (client, server, tools) = try await connect(EchoDriver())
    defer { Task { await server.stop() } }
    _ = try await client.callTool(name: "observe", arguments: [:])
    _ = try await client.callTool(
      name: "fill_secret", arguments: ["ref": "e2", "name": "PIN"])
    _ = try await client.callTool(name: "fill", arguments: ["ref": "e2", "text": "plain"])
    let before = try #require(await tools.latest).generation

    let pictured = try await client.callTool(name: "screenshot", arguments: [:])
    #expect(pictured.isError != true)
    #expect(try #require(await tools.latest).generation == before)
  }

  @Test func aScreenshotOfAnAppThatQuitIsTaken() async throws {
    let driver = EchoDriver()
    let (client, server, _) = try await connect(driver)
    defer { Task { await server.stop() } }
    _ = try await client.callTool(name: "observe", arguments: [:])
    _ = try await client.callTool(
      name: "fill_secret", arguments: ["ref": "e2", "name": "PASSWORD"])
    driver.gone.withLock { $0 = true }

    let pictured = try await client.callTool(name: "screenshot", arguments: [:])
    #expect(pictured.isError != true)
    #expect(driver.screenshotsTaken == 1)
  }
}
