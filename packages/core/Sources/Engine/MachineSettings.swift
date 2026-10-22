import CrampetPrimitives
import Foundation

/// What this machine's user has set for Crampet, in `settings.json` in the store: not a project's
/// (those are `crampet.yaml`), and read by the app and the CLI alike. A missing file is the
/// defaults; unknown keys are kept out, so an older Crampet drops what a newer one wrote.
struct MachineSettings: Codable, Sendable, Hashable {
  /// The `claude` executable to use instead of the one found on `PATH`.
  var claudePath: String?

  init(claudePath: String? = nil) {
    self.claudePath = claudePath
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

  /// - Throws: `STORAGE_FAILED` when the file can't be written.
  func write(to file: URL) throws {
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
