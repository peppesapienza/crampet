import CrampetFlows
import CrampetPrimitives
import Foundation

/// A project's flow files, `.crampet/flows/**/*.flow.yaml`: the `FlowRepository` on disk. Files
/// are the source of truth for flow content (docs/02-architecture.md §5), so every call reads them
/// afresh; a run loads the library once and keeps it.
public struct FlowFiles: FlowRepository {
  /// The project's `.crampet/flows` folder. It may not exist yet: then there are no flows, and
  /// saving creates it.
  public let directory: URL

  public init(directory: URL) {
    self.directory = directory
  }

  public func library() async throws -> FlowLibrary {
    try FlowLibrary(files: try read())
  }

  public func save(_ flow: Flow) async throws {
    let path = try await library().saving(flow).path
    let file = directory.appending(path: path)
    do {
      try FileManager.default.createDirectory(
        at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
      try Data(flow.yaml.utf8).write(to: file, options: .atomic)
    } catch {
      throw CrampetError(
        code: .internal, message: "Couldn't write \(path): \(error.localizedDescription)")
    }
  }

  /// Each flow file's text, by its path under `directory`.
  private func read() throws -> [String: String] {
    let (manager, root) = (FileManager.default, directory.path(percentEncoded: false))
    guard manager.fileExists(atPath: root) else { return [:] }
    let paths: [String]
    do {
      paths = try manager.subpathsOfDirectory(atPath: root)
    } catch {
      throw CrampetError(
        code: .internal,
        message: "Couldn't list the flows in \(root): \(error.localizedDescription)")
    }
    var files: [String: String] = [:]
    for path in paths where path.hasSuffix(Flow.fileExtension) {
      do {
        files[path] = try String(contentsOf: directory.appending(path: path), encoding: .utf8)
      } catch {
        throw CrampetError(
          code: .flowInvalid, message: "\(path): couldn't read it: \(error.localizedDescription)")
      }
    }
    return files
  }
}
