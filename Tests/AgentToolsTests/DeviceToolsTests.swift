import CrampetAgentTools
import CrampetDevice
import CrampetPrimitives
import Foundation
import MCP
import Synchronization
import Testing

/// The device tools over MCP, on a fake two-screen app.
struct DeviceToolsTests {
  @Test func actionsReturnTheSettledScreenAndStaleRefsAreErrors() async throws {
    let session = DeviceSession(
      appID: "app", driver: TwoScreenDriver(), settleTimeout: .seconds(2),
      pollInterval: .milliseconds(10))
    let tools = DeviceTools(session: session)
    let server = AgentToolServer()
    defer { Task { await server.stop() } }
    let client = try await AgentToolServerTests.connect(
      to: try await server.openSession(try tools.tools()))

    #expect(
      try await client.listTools().tools.map(\.name)
        == ["observe", "tap", "fill", "hide_keyboard", "finish"])

    let welcome = try await client.callTool(name: "observe", arguments: [:])
    #expect(welcome.content.text.contains(#"e2 [button] "Sign in" id=welcome.signIn"#))

    let tapped = try await client.callTool(name: "tap", arguments: ["ref": "e2"])
    #expect(tapped.isError != true)
    #expect(tapped.content.text.hasPrefix("Tapped e2. The screen changed:"))
    #expect(tapped.content.text.contains(#"e4 [textField] id=signIn.email"#))

    let stale = try await client.callTool(name: "tap", arguments: ["ref": "e2"])
    #expect(stale.isError == true)
    #expect(stale.content.text.contains("isn't on the latest screen"))

    let filled = try await client.callTool(
      name: "fill", arguments: ["ref": "e4", "text": "qa@example.com"])
    #expect(filled.isError != true)

    _ = try await client.callTool(name: "finish", arguments: ["summary": "Signed in."])
    #expect(tools.finishSummary == "Signed in.")
  }
}

/// Welcome until the first tap, then Sign in.
final class TwoScreenDriver: UIDriver {
  private let tapped = Mutex(false)

  func snapshot(of appID: String, generation: Int, firstRef: Int) async throws -> Snapshot {
    let onSignIn = tapped.withLock { $0 }
    var next = firstRef
    func ref() -> ElementRef {
      defer { next += 1 }
      return ElementRef(next)
    }
    let frame = Rect(x: 0, y: 100, width: 200, height: 44)
    let rootRef = ref()
    let children =
      onSignIn
      ? [
        ElementNode(
          ref: ref(), role: .textField, nativeType: "TextField", identifier: "signIn.email",
          frame: frame)
      ]
      : [
        ElementNode(
          ref: ref(), role: .button, nativeType: "Button", identifier: "welcome.signIn",
          label: "Sign in", frame: frame)
      ]
    return Snapshot(
      generation: generation, appID: appID,
      root: ElementNode(
        ref: rootRef, role: .application, nativeType: "Application",
        frame: Rect(x: 0, y: 0, width: 400, height: 800), children: children),
      system: [], screen: Size(width: 400, height: 800), takenAt: Date())
  }

  func act(_ action: ElementAction, on target: ElementTarget, in appID: String, timeout: Duration)
    async throws -> ActionOutcome
  {
    tapped.withLock { $0 = true }
    return ActionOutcome(method: .element, resolvedFrame: nil, matches: 1)
  }

  func hideKeyboard(in appID: String) async throws {}
}

extension Array where Element == Tool.Content {
  /// The text blocks, joined.
  fileprivate var text: String {
    compactMap { if case .text(let text, _, _) = $0 { text } else { nil } }.joined(separator: "\n")
  }
}
