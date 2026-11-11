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
  /// is never in the arguments, a result or an error the agent sees (boundary 7): the session
  /// redacts it through `scope`, where it is added before the device is touched so a driver error
  /// that quotes what was typed is covered too.
  /// How every tool here takes a picture. An image can't be redacted (boundary 7), so it's refused
  /// while the screen's tree shows a resolved secret (a masked field shows bullets). The scope is
  /// read in the device's turn, so a secret typed by a call queued before this one counts.
  ///
  /// - Throws: `UNSUPPORTED` naming the secrets on screen.
  func screenshot(scale: Double) async throws -> DeviceFrame {
    let scope = scope
    return try await session.screenshot(scale: scale) { snapshot in
      let shown = snapshot.secretsShown(scope.resolved)
      guard shown.isEmpty else {
        throw CrampetError(
          code: .unsupported,
          message: """
            \(shown.map { "${secrets.\($0)}" }.joined(separator: ", ")) is on the screen, and \
            a picture can't hide it
            """,
          hint: "Use `observe`, which shows it redacted, or clear the field first")
      }
    }
  }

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
      scope.add(value, named: arguments.name)
      let report = try await traced(.fillSecret(name: arguments.name), on: ref) {
        try await session.fill(ref, with: value)
      }
      return .text("Filled \(ref) with ${secrets.\(arguments.name)}. " + Self.describe(report))
    }
  }
}
