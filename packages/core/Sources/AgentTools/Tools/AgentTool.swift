import CrampetPrimitives
import Foundation
import MCP

/// A tool an agent can call: a snake_case name, a description, a JSON Schema for its arguments and
/// the code that runs it.
public struct AgentTool: Sendable {
  public let name: String
  public let description: String
  let inputSchema: Value
  private let call: @Sendable ([String: Value]) async -> ToolOutput

  /// - Parameters:
  ///   - inputSchema: JSON Schema of the arguments object, as JSON text. Use
  ///     `"additionalProperties": false` so the model gets told about typos.
  ///   - run: Gets the arguments decoded as `Arguments`. A thrown error becomes an error result
  ///     the agent sees, not a protocol error.
  /// - Throws: `INVALID_ARGS` when `inputSchema` isn't a JSON object.
  public init<Arguments: Decodable & Sendable>(
    name: String,
    description: String,
    inputSchema: String,
    arguments: Arguments.Type = Arguments.self,
    run: @escaping @Sendable (Arguments) async throws -> ToolOutput
  ) throws {
    guard let schema = try? JSONDecoder().decode(Value.self, from: Data(inputSchema.utf8)),
      schema.objectValue != nil
    else {
      throw CrampetError(
        code: .invalidArguments, message: "The input schema of `\(name)` isn't a JSON object")
    }
    self.name = name
    self.description = description
    self.inputSchema = schema
    self.call = { values in
      let arguments: Arguments
      do {
        arguments = try JSONDecoder().decode(Arguments.self, from: JSONEncoder().encode(values))
      } catch {
        return .error("Invalid arguments for \(name): \(error)")
      }
      do {
        return try await run(arguments)
      } catch let error as CrampetError {
        return .error(error.description)
      } catch {
        return .error("\(error)")
      }
    }
  }

  /// This tool with every result, errors included, passed through `transform` on its way out.
  func mappingOutput(_ transform: @escaping @Sendable (ToolOutput) -> ToolOutput) -> AgentTool {
    AgentTool(name: name, description: description, inputSchema: inputSchema) { [call] values in
      transform(await call(values))
    }
  }

  private init(
    name: String, description: String, inputSchema: Value,
    call: @escaping @Sendable ([String: Value]) async -> ToolOutput
  ) {
    self.name = name
    self.description = description
    self.inputSchema = inputSchema
    self.call = call
  }

  var definition: Tool {
    Tool(name: name, description: description, inputSchema: inputSchema)
  }

  func callAsFunction(_ arguments: [String: Value]) async -> ToolOutput {
    await call(arguments)
  }
}

/// What a tool call returns to the agent: text, optionally an image, and whether it failed.
public struct ToolOutput: Hashable, Sendable {
  public struct Image: Hashable, Sendable {
    public let data: Data
    /// e.g. `image/png`.
    public let mimeType: String

    public init(data: Data, mimeType: String) {
      self.data = data
      self.mimeType = mimeType
    }
  }

  public let text: String
  public let image: Image?
  public let isError: Bool

  public init(text: String, image: Image? = nil, isError: Bool = false) {
    self.text = text
    self.image = image
    self.isError = isError
  }

  public static func text(_ text: String) -> ToolOutput { ToolOutput(text: text) }
  public static func error(_ message: String) -> ToolOutput {
    ToolOutput(text: message, isError: true)
  }

  /// With `redaction` applied to the text, which is all it can reach: an image is left as is.
  func redacting(_ redaction: SecretRedaction) -> ToolOutput {
    ToolOutput(text: redaction.redacting(text), image: image, isError: isError)
  }

  var result: CallTool.Result {
    var content: [Tool.Content] = [.text(text: text, annotations: nil, _meta: nil)]
    if let image {
      content.append(
        .image(
          data: image.data.base64EncodedString(), mimeType: image.mimeType, annotations: nil,
          _meta: nil))
    }
    return CallTool.Result(content: content, isError: isError ? true : nil)
  }
}
