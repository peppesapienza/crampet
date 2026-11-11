import CrampetAgentTools
import CrampetDevice
import CrampetDeviceTestSupport
import CrampetPrimitives
import Foundation
import MCP
import Testing

/// The device tools over MCP, on a scripted two-screen app: Welcome, then Sign in.
struct DeviceToolsTests {
  @Test func actionsReturnTheSettledScreenAndStaleRefsAreErrors() async throws {
    let driver = ScriptedDriver(screens: [
      [.init(.button, "Button", identifier: "welcome.signIn", label: "Sign in")],
      [.init(.textField, "TextField", identifier: "signIn.email")],
    ])
    let tools = DeviceTools(session: DeviceSession(driver))
    let server = AgentToolServer()
    defer { Task { await server.stop() } }
    let client = try await Client.connected(
      to: try await server.openSession(try tools.tools(), scope: tools.scope))

    #expect(
      try await client.listTools().tools.map(\.name)
        == [
          "observe", "tap", "fill", "hide_keyboard", "ask_user", "finish", "screenshot",
          "long_press", "scroll", "swipe", "back", "handle_alert", "wait_for",
        ])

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
    #expect(tools.takeTurnEnd() == .finished(summary: "Signed in.", assertions: []))
  }
}
