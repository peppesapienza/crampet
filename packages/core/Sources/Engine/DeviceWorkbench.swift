import CrampetAgentTools
import CrampetDevice
import CrampetPrimitives
import Foundation
import Synchronization

/// What `Engine.openDevice` asks for: which simulator, in which locale, with which secrets, and how
/// the app starts.
public struct DeviceRequest: Sendable, Hashable {
  /// A simulator to use, by id, instead of the model `crampet.yaml` pins.
  public var device: DeviceID?
  /// The simulator's language and region; `nil` for `crampet.yaml`'s (D29).
  public var locale: DeviceLocale?
  /// An environment `crampet.yaml` declares: where `fill_secret` finds its secrets (D40).
  public var environment: String?
  /// Passed to the app on every launch, such as the fixture's `-crampetSkipLogin`.
  public var launchArguments: [String]

  public init(
    device: DeviceID? = nil, locale: DeviceLocale? = nil, environment: String? = nil,
    launchArguments: [String] = []
  ) {
    self.device = device
    self.locale = locale
    self.environment = environment
    self.launchArguments = launchArguments
  }
}

/// What a device tool returned, as the agent would see it.
public struct DeviceToolResult: Sendable, Hashable {
  public let text: String
  /// Where the picture the tool returned was saved, if it returned one.
  public let image: URL?
  public let isError: Bool
}

/// The device tools of docs/06-agents.md §2 on a live device, called by name from outside an
/// agent: the tool layer is the one an agent gets (guards, redaction and refs included), so what a
/// call returns is what an agent would have seen. Refs live in the session, so they hold from one
/// call to the next for as long as it is open.
public final class DeviceWorkbench: Sendable {
  /// A tool an agent can call.
  public struct Tool: Sendable, Hashable {
    public let name: String
    public let description: String
    /// JSON Schema of its arguments.
    public let inputSchema: String

    public init(name: String, description: String, inputSchema: String) {
      self.name = name
      self.description = description
      self.inputSchema = inputSchema
    }
  }

  public let device: DeviceInfo
  public let appID: String
  /// The driver's log.
  public let driverLog: URL
  /// Where pictures from `screenshot` are saved.
  public let folder: URL
  public let tools: [Tool]

  private let byName: [String: AgentTool]
  private let scope: SecretScope
  private let driver: any LaunchedDriver
  private let pictures = Mutex(0)

  init(
    device: DeviceInfo, appID: String, driver: any LaunchedDriver, driverLog: URL, folder: URL,
    tools: [AgentTool], scope: SecretScope
  ) {
    self.device = device
    self.appID = appID
    self.driver = driver
    self.driverLog = driverLog
    self.folder = folder
    self.tools = tools.map {
      Tool(name: $0.name, description: $0.description, inputSchema: $0.inputSchemaText)
    }
    byName = Dictionary(uniqueKeysWithValues: tools.map { ($0.name, $0) })
    self.scope = scope
  }

  /// Calls the tool `name` with `arguments`, a JSON object as text (empty for none). A refusal
  /// (a stale ref, an element that isn't there) is an error result, as it is for an agent.
  ///
  /// - Throws: `INVALID_ARGS` for an unknown tool or arguments that aren't a JSON object;
  ///   `STORAGE_FAILED` when a picture can't be saved.
  public func call(_ name: String, arguments: String = "") async throws -> DeviceToolResult {
    guard let tool = byName[name] else {
      throw CrampetError(
        code: .invalidArguments, message: "There is no tool `\(name)`",
        hint: "The tools are \(tools.map(\.name).joined(separator: ", "))")
    }
    let output = try await tool.call(arguments: arguments)
    // As `AgentToolServer` does (boundary 7): the tools don't redact, and the scope is read after
    // the call because `fill_secret` adds to it while it runs.
    return DeviceToolResult(
      text: scope.redaction.redacting(output.text), image: try output.image.map(save),
      isError: output.isError)
  }

  /// Stops the driver. The simulator stays booted, as after a run.
  public func stop() async {
    await driver.stop()
  }

  private func save(_ image: ToolOutput.Image) throws -> URL {
    let number = pictures.withLock {
      $0 += 1
      return $0
    }
    let file = folder.appending(
      path: "screenshot-\(String(format: "%03d", number)).\(image.mimeType.imageExtension)")
    do {
      try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
      try image.data.write(to: file)
    } catch {
      throw CrampetError(
        code: .storageFailed, message: "Couldn't save the screenshot to \(file.path)",
        hint: error.localizedDescription)
    }
    return file
  }
}

extension String {
  /// `jpg` for `image/jpeg`.
  fileprivate var imageExtension: String {
    switch self {
    case "image/jpeg": "jpg"
    case "image/png": "png"
    default: "bin"
    }
  }
}
