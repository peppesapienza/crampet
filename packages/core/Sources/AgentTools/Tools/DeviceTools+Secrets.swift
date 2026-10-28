import CrampetDevice
import CrampetPrimitives
import CrampetProjects
import Foundation

extension DeviceTools {
  struct FillSecret: Decodable, Sendable {
    let ref: String
    let name: String
  }

  /// `fill_secret`: the value is resolved here, in the tool layer, and typed like `fill`'s text. It
  /// is never in the arguments, a result or an error the agent sees (boundary 7): `tools()`
  /// redacts it from them, and it is recorded in `resolved` before the device is touched so a
  /// driver error that quotes what was typed is covered too.
  func fillSecretTool() throws -> AgentTool? {
    guard let secrets else { return nil }
    return try AgentTool(
      name: "fill_secret",
      description: """
        Replaces the text of a text field (by ref from the most recent screen) with the secret \
        `name` (a name from the project's secrets, such as `PASSWORD`); you never see its value. \
        It focuses the field itself. Returns the screen once it settles.
        """,
      inputSchema: Self.refSchema(
        extra: #","name":{"type":"string","pattern":"^[A-Za-z_][A-Za-z0-9_]*$"}"#,
        required: "name"),
      arguments: FillSecret.self
    ) { [self] arguments in
      let ref = ElementRef(rawValue: arguments.ref)
      let value = try await secrets.secret(arguments.name)
      resolved.withLock { $0[arguments.name] = value }
      return .text(
        "Filled \(ref) with ${secrets.\(arguments.name)}. "
          + Self.describe(try await session.fill(ref, with: value)))
    }
  }
}
