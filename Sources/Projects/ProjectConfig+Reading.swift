import CrampetPrimitives
import CrampetYAML

extension ProjectConfig {
  /// Reads `crampet.yaml` strictly (D17): unknown keys, values of the wrong kind and broken
  /// invariants throw `CONFIG_INVALID`, located by file, line and column. `source` is the file's
  /// path, for messages.
  public init(yaml: String, source: String? = nil) throws {
    self = try Self.file.decode(ProjectConfig.self, from: yaml, source: source)
  }

  static let file = YAMLFormat(name: "crampet.yaml", errorCode: .configInvalid)
}
