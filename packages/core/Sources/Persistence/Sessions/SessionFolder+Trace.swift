import CrampetDevice
import CrampetPrimitives
import Foundation

extension SessionFolder {
  /// An authoring session's `InteractionTrace`, as AgentTools recorded it: redacted already
  /// (boundary 7), and what synthesis and healing read back.
  public var trace: URL { url.appending(path: "trace.json") }

  /// Writes `trace` to `trace.json`, replacing the last one: a trace only grows until a rejected
  /// recording starts it over, so the latest write has all of the current one.
  ///
  /// - Throws: `STORAGE_FAILED` when it can't be written.
  public func write(_ trace: InteractionTrace) throws {
    do {
      try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
      try JSONEncoder.sessionFiles.encode(trace).write(to: self.trace, options: .atomic)
    } catch {
      throw CrampetError(
        code: .storageFailed,
        message: "Couldn't write the trace to \(self.trace.path(percentEncoded: false))",
        hint: error.localizedDescription)
    }
  }

  /// The trace `write(_:)` wrote.
  ///
  /// - Throws: `STORAGE_FAILED` when it's missing or doesn't read.
  public func readTrace() throws -> InteractionTrace {
    do {
      return try JSONDecoder.sessionFiles.decode(
        InteractionTrace.self, from: Data(contentsOf: trace))
    } catch {
      throw CrampetError(
        code: .storageFailed,
        message: "Couldn't read the trace at \(trace.path(percentEncoded: false))",
        hint: error.localizedDescription)
    }
  }
}
