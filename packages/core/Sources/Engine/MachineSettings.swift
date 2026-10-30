import CrampetPrimitives
import Foundation

/// What this machine's user has set for Crampet, in `settings.json` in the store: not a project's
/// (those are `crampet.yaml`), and read by the app and the CLI alike. A missing file is the
/// defaults; unknown keys are kept out, so an older Crampet drops what a newer one wrote.
struct MachineSettings: Codable, Sendable, Hashable {
  /// An agent variable set in Crampet (ADR-0017). A secret's value is in the Keychain, not here.
  struct AgentVariable: Codable, Sendable, Hashable {
    var name: String
    /// `nil` for a secret.
    var value: String?
    var secret: Bool
  }

  /// The `claude` executable to use instead of the one found on `PATH`.
  var claudePath: String?
  /// The `CLAUDE_CONFIG_DIR` agents run with; `nil` is the user's own `~/.claude` (ADR-0017).
  var claudeConfigDirectory: String?
  /// In the order they were added. Optional so a file without them still decodes.
  var agentVariables: [AgentVariable]?

  init(
    claudePath: String? = nil, claudeConfigDirectory: String? = nil,
    agentVariables: [AgentVariable]? = nil
  ) {
    self.claudePath = claudePath
    self.claudeConfigDirectory = claudeConfigDirectory
    self.agentVariables = agentVariables
  }

  /// - Throws: `STORAGE_FAILED` when the file exists but can't be read.
  init(at file: URL) throws {
    let data: Data
    do {
      data = try Data(contentsOf: file)
    } catch CocoaError.fileReadNoSuchFile {
      self.init()
      return
    } catch {
      throw CrampetError(
        code: .storageFailed, message: "Can't read \(file.path(percentEncoded: false)): \(error)")
    }
    do {
      self = try JSONDecoder().decode(Self.self, from: data)
    } catch {
      throw CrampetError(
        code: .storageFailed,
        message: "\(file.path(percentEncoded: false)) isn't valid settings: \(error)",
        hint: "Fix it, or delete it to go back to the defaults")
    }
  }

  /// Reads the file, applies `change` and writes it back while holding a lock on a file beside it,
  /// so the app and the CLI changing different settings at once don't undo each other.
  ///
  /// - Throws: `STORAGE_FAILED` when the file can't be read, locked or written.
  static func update(at file: URL, _ change: (inout Self) -> Void) throws {
    try FileManager.default.createDirectory(
      at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
    let lock = open(file.appendingPathExtension("lock").path, O_CREAT | O_RDWR, 0o600)
    guard lock >= 0, flock(lock, LOCK_EX) == 0 else {
      if lock >= 0 { close(lock) }
      throw CrampetError(
        code: .storageFailed, message: "Can't lock \(file.path(percentEncoded: false))")
    }
    defer { close(lock) }  // also releases the lock
    var settings = try Self(at: file)
    change(&settings)
    try settings.write(to: file)
  }

  /// - Throws: `STORAGE_FAILED` when the file can't be written.
  private func write(to file: URL) throws {
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
    do {
      try FileManager.default.createDirectory(
        at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
      try encoder.encode(self).write(to: file, options: .atomic)
    } catch {
      throw CrampetError(
        code: .storageFailed, message: "Can't write \(file.path(percentEncoded: false)): \(error)")
    }
  }
}
