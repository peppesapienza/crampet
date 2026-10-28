import CrampetDevice
import CrampetPrimitives
import CrampetProcesses
import Foundation
import MCP
import Synchronization
import Testing

@testable import CrampetAgentTools
@testable import CrampetDeviceIOS

/// The navigation tools of `DeviceTools` on the fixture app, as an agent drives them: through the
/// real driver, by ref.
///
///     CRAMPET_E2E=1 swift test --package-path packages/core --filter AgentToolsE2ETests
extension E2E {
  @Suite
  struct AgentToolsE2ETests {
    static let signedIn = ["-crampetSkipLogin", "-crampetDisableAnimations"]

    @Test(.timeLimit(.minutes(30)))
    func navigationToolsDriveTheFixture() async throws {
      try await E2E.withFixture(arguments: Self.signedIn, reinstall: true) { client, device in
        let session = DeviceSession(appID: E2E.appID, driver: XCUITestUIDriver(client: client))
        let relauncher = LifecycleRelauncher(
          lifecycle: SimctlLifecycle(), device: device, appID: E2E.appID,
          build: try await E2E.fixtureApp(runner: ProcessRunner()), arguments: Self.signedIn)
        let agent = try Agent(DeviceTools(session: session, relauncher: relauncher).tools())

        let home = try await agent.call("observe")
        #expect(home.text.contains("home.greeting"))

        let shot = try await agent.call("screenshot")
        #expect(!shot.isError, "\(shot.text)")
        let picture = try #require(shot.image)
        #expect(picture.mimeType == "image/jpeg" && picture.data.starts(with: [0xFF, 0xD8]))

        // A permission prompt over the app: answered with handle_alert, not a ref.
        try await agent.tap("Settings")
        _ = try await agent.call("tap", ["ref": try agent.ref(of: "settings.location")])
        let alert = try await agent.call("handle_alert", ["action": "dismiss"])
        #expect(alert.isError == false && alert.text.hasPrefix("Answered the alert (dismiss)."))
        let denied = try await agent.call(
          "wait_for", ["text": "Location: denied", "timeout_ms": 5000])
        #expect(denied.text.hasPrefix(#""Location: denied" is visible."#))
        let none = try await agent.call("handle_alert", ["action": "accept"])
        #expect(none.isError, "no prompt is showing")

        // A pushed screen, left with back.
        let about = try await agent.tap("About (UIKit)")
        #expect(about.text.contains("Tapped"))
        let back = try await agent.call("back")
        #expect(back.isError == false && back.text.hasPrefix("Went back. The screen changed:"))
        #expect(back.text.contains("settings.location"))
        let root = try await agent.call("back")
        #expect(root.isError, "the root screen has no back button")

        // Gestures on the Settings list.
        let scrolled = try await agent.call("scroll", ["direction": "down"])
        #expect(scrolled.isError == false && scrolled.text.hasPrefix("Scrolled down."))
        let swiped = try await agent.call("swipe", ["direction": "down"])
        #expect(swiped.isError == false && swiped.text.hasPrefix("Swiped down."))
        let pressed = try await agent.call(
          "long_press", ["ref": try agent.ref(of: "Help (Web)"), "duration_ms": 600])
        #expect(pressed.isError == false && pressed.text.hasPrefix("Long-pressed"))

        let gone = try await agent.call(
          "wait_for", ["text": "No such text", "state": "gone", "timeout_ms": 500])
        #expect(gone.text.hasPrefix(#""No such text" is gone."#))
        let timedOut = try await agent.call(
          "wait_for", ["text": "No such text", "timeout_ms": 500])
        #expect(timedOut.text.hasPrefix("Timed out after 500 ms"))

        // Back to the first screen: signed in, on Home.
        let relaunched = try await agent.call("relaunch", ["clear_state": false])
        #expect(relaunched.text.hasPrefix("Relaunched."))
        #expect(relaunched.text.contains("home.greeting"))

        // Reinstalled from the build, it still opens on Home, with nothing left of the visit.
        try await agent.tap("Settings")
        let reset = try await agent.call("relaunch", ["clear_state": true])
        #expect(reset.text.hasPrefix("Relaunched with a clean state."))
        #expect(reset.text.contains("home.greeting"))
      }
    }
  }
}

/// Calls tools by name, as the MCP endpoint does, and finds refs in the last screen it showed.
private final class Agent: Sendable {
  private let tools: [String: AgentTool]
  private let lastScreen = Mutex<String>("")

  init(_ tools: [AgentTool]) {
    self.tools = Dictionary(uniqueKeysWithValues: tools.map { ($0.name, $0) })
  }

  func call(_ name: String, _ arguments: [String: Value] = [:]) async throws -> ToolOutput {
    let tool = try #require(tools[name], "no tool \(name)")
    let output = await tool(arguments)
    if output.text.contains("[") { lastScreen.withLock { $0 = output.text } }
    return output
  }

  @discardableResult
  func tap(_ name: String) async throws -> ToolOutput {
    let output = try await call("tap", ["ref": try ref(of: name)])
    #expect(!output.isError, "\(output.text)")
    return output
  }

  /// The ref of the line of the last screen that has `name` as its label or identifier.
  func ref(of name: String) throws -> Value {
    let line = try #require(
      lastScreen.withLock { $0 }.split(separator: "\n").first {
        $0.contains("\"\(name)\"") || $0.contains("id=\(name)")
      }, "no \(name) on the last screen")
    return .string(String(try #require(line.split(separator: " ").first { $0.hasPrefix("e") })))
  }
}
