import CrampetDevice
import CrampetExecution
import CrampetPrimitives
import Foundation

extension SessionFolder {
  /// Writes `files` into `artifacts/` under their D30 names (`RunResult.evidenceFiles`): snapshots
  /// one element per line (D65), screenshots as they are, crash reports copied; an existing file is
  /// replaced. Snapshots come redacted from the runner (D26, boundary 7).
  ///
  /// - Throws: `INVALID_ARGS` for a path outside `artifacts/`; `STORAGE_FAILED` when a file can't be
  ///   written.
  public func write(_ files: [EvidenceFile]) throws {
    for file in files {
      let destination = try artifact(file.path)
      do {
        try FileManager.default.createDirectory(
          at: destination.deletingLastPathComponent(), withIntermediateDirectories: true)
        switch file.contents {
        case .snapshot(let snapshot):
          try SnapshotFile(snapshot).data().write(to: destination, options: .atomic)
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

  /// Writes `data` as the file at `path` in `artifacts/`, replacing one there.
  ///
  /// - Throws: `INVALID_ARGS` for a path outside `artifacts/`; `STORAGE_FAILED` when it can't be
  ///   written.
  public func writeArtifact(_ data: Data, at path: String) throws {
    let destination = try artifact(path)
    do {
      try FileManager.default.createDirectory(
        at: destination.deletingLastPathComponent(), withIntermediateDirectories: true)
      try data.write(to: destination, options: .atomic)
    } catch {
      throw CrampetError(
        code: .storageFailed,
        message: "Couldn't write the evidence \(path): \(error.localizedDescription)")
    }
  }

  /// A file in `artifacts/`, by its path there and its size.
  public struct Artifact: Sendable, Hashable {
    /// `auth.login/004-s1~s3.png`, or `driver.log`.
    public let path: String
    public let bytes: Int
  }

  /// Every file in `artifacts/`, sorted by path, so a flow's files come in run order (D30). None
  /// when the folder doesn't exist yet: a session writes it once it has evidence.
  ///
  /// - Throws: `STORAGE_FAILED` when the folder can't be read.
  public func artifactFiles() throws -> [Artifact] {
    let root = artifacts.path(percentEncoded: false)
    guard FileManager.default.fileExists(atPath: root) else { return [] }
    do {
      let keys: Set<URLResourceKey> = [.isRegularFileKey, .fileSizeKey]
      // The enumerator skips a folder it can't read unless told otherwise: a flow's evidence
      // would go missing without a word.
      var failure: (any Error)?
      let enumerator = FileManager.default.enumerator(
        at: artifacts, includingPropertiesForKeys: Array(keys), options: .skipsHiddenFiles
      ) { _, error in
        failure = error
        return false
      }
      let prefix = artifacts.standardizedFileURL.path(percentEncoded: false)
      var files: [Artifact] = []
      while let url = enumerator?.nextObject() as? URL {
        let values = try url.resourceValues(forKeys: keys)
        guard values.isRegularFile == true else { continue }
        let path = url.standardizedFileURL.path(percentEncoded: false)
        files.append(
          Artifact(
            path: String(path.dropFirst(prefix.count).drop { $0 == "/" }),
            bytes: values.fileSize ?? 0))
      }
      if let failure { throw failure }
      return files.sorted { $0.path < $1.path }
    } catch {
      throw CrampetError(
        code: .storageFailed,
        message: "Couldn't read the evidence in \(root): \(error.localizedDescription)")
    }
  }

  /// The snapshot `write` wrote at `url`. A nested tree written before D65 isn't read.
  ///
  /// - Throws: `STORAGE_FAILED` when it can't be read or isn't a snapshot.
  public static func snapshot(at url: URL) throws -> Snapshot {
    do {
      return try JSONDecoder.sessionFiles.decode(SnapshotFile.self, from: Data(contentsOf: url))
        .snapshot
    } catch {
      throw CrampetError(
        code: .storageFailed,
        message:
          "Couldn't read the snapshot \(url.lastPathComponent): \(error.localizedDescription)")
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
