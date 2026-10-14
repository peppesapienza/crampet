import CrampetExecution
import CrampetPrimitives
import Foundation

extension SessionFolder {
  /// Writes `files` into `artifacts/` under their D30 names (`RunResult.evidenceFiles`): snapshots
  /// as JSON (times as in the event log), screenshots as they are, crash reports copied. A file
  /// that's already there is replaced. Snapshots come redacted from the runner (D26, boundary 7).
  ///
  /// - Throws: `INVALID_ARGS` for a path outside `artifacts/`; `STORAGE_FAILED` when a file
  ///   can't be written.
  public func write(_ files: [EvidenceFile]) throws {
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
    encoder.dateEncodingStrategy = .iso8601
    for file in files {
      let destination = try artifact(file.path)
      do {
        try FileManager.default.createDirectory(
          at: destination.deletingLastPathComponent(), withIntermediateDirectories: true)
        switch file.contents {
        case .snapshot(let snapshot):
          try encoder.encode(snapshot).write(to: destination, options: .atomic)
        case .png(let data):
          try data.write(to: destination, options: .atomic)
        case .copy(let source):
          if FileManager.default.fileExists(atPath: destination.path(percentEncoded: false)) {
            try FileManager.default.removeItem(at: destination)
          }
          try FileManager.default.copyItem(at: source, to: destination)
        }
      } catch {
        throw CrampetError(
          code: .storageFailed,
          message: "Couldn't write the evidence \(file.path): \(error.localizedDescription)")
      }
    }
  }

  /// The file at `path` in `artifacts/`, which it mustn't leave.
  private func artifact(_ path: String) throws -> URL {
    let components = path.split(separator: "/", omittingEmptySubsequences: false)
    guard components.allSatisfy({ !["", ".", ".."].contains($0) }) else {
      throw CrampetError(
        code: .invalidArguments, message: "`\(path)` isn't a path inside a session's artifacts")
    }
    return artifacts.appending(path: path)
  }
}
