import CrampetAgentTools
import CrampetDevice
import CrampetPrimitives
import CrampetProjects
import Foundation
import Synchronization
import Testing

/// `DeviceTools` recording a trace, called directly as `crampet device` does: the trace is the
/// recorder's, so no MCP server is needed to check it.
struct TracedTools {
  let tools: DeviceTools
  let recorder: TraceRecorder

  init(
    _ driver: some UIDriver, relauncher: (any AppRelauncher)? = nil,
    secrets: (any SecretProvider)? = nil, dangerousLabels: DangerousLabels = DangerousLabels()
  ) {
    let scope = SecretScope()
    recorder = TraceRecorder(scope: scope)
    tools = DeviceTools(
      session: DeviceSession(driver, settleTimeout: .milliseconds(100)), relauncher: relauncher,
      secrets: secrets, scope: scope, recorder: recorder, dangerousLabels: dangerousLabels)
  }

  /// Calls the tool `name` with `arguments`, a JSON object as text.
  @discardableResult
  func call(_ name: String, _ arguments: String = "") async throws -> ToolOutput {
    guard let tool = try tools.tools().first(where: { $0.name == name }) else {
      throw CrampetError(code: .invalidArguments, message: "No tool \(name)")
    }
    return try await tool.call(arguments: arguments)
  }

  /// The latest screen, redacted, after a first `observe` when there's none yet.
  func screen() async throws -> Snapshot {
    if let latest = await tools.latest { return latest }
    try await call("observe")
    return try #require(await tools.latest)
  }

  var actions: [InteractionTrace.Action] {
    recorder.trace.entries.compactMap {
      if case .action(let action) = $0 { action } else { nil }
    }
  }
}

extension Snapshot {
  /// The ref of the first element whose label, text or identifier is `name`, as the agent writes
  /// it.
  func ref(_ name: String) throws -> String {
    let node = ([root] + system).lazy.compactMap {
      $0.first { [$0.label, $0.text, $0.identifier].contains(name) }
    }.first
    return "\(try #require(node).ref)"
  }
}

/// Records what it was asked to relaunch with.
final class FakeAppRelauncher: AppRelauncher {
  private let recorded = Mutex<[Bool]>([])
  var requests: [Bool] { recorded.withLock { $0 } }

  func relaunch(clearState: Bool) async throws {
    recorded.withLock { $0.append(clearState) }
  }
}
