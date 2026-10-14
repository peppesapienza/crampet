import CrampetPrimitives
import CrampetYAML

extension ProjectConfig {
  /// Reads `crampet.yaml`, strictly (D17): unknown keys, values of the wrong kind and broken
  /// invariants are errors, located by file, line and column.
  ///
  /// - Parameter source: The file's path, for error messages.
  /// - Throws: `CONFIG_INVALID`.
  public init(yaml: String, source: String? = nil) throws {
    self = try Self.file.decode(ProjectConfig.self, from: yaml, source: source)
  }

  static let file = YAMLFormat(
    name: "crampet.yaml", errorCode: .configInvalid,
    unsupportedHint: "This Crampet runs iOS apps only (ADR-0008)")
}
