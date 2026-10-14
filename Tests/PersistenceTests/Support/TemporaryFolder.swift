import Foundation

/// Runs `body` with a new, empty folder, removed afterwards.
func withTemporaryFolder(_ body: (URL) async throws -> Void) async throws {
  let folder = FileManager.default.temporaryDirectory.appending(
    path: "PersistenceTests-\(UUID().uuidString)", directoryHint: .isDirectory)
  try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
  defer { try? FileManager.default.removeItem(at: folder) }
  try await body(folder)
}

extension URL {
  /// The paths of the files under this folder, relative to it, sorted.
  var filePaths: [String] {
    let root = path(percentEncoded: false)
    let paths = (try? FileManager.default.subpathsOfDirectory(atPath: root)) ?? []
    return paths.filter { path in
      var isFolder: ObjCBool = false
      FileManager.default.fileExists(atPath: appending(path: path).path(), isDirectory: &isFolder)
      return !isFolder.boolValue
    }.sorted()
  }
}
