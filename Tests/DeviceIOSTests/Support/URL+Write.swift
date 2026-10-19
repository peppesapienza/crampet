import Foundation

extension URL {
  /// Writes `contents` to `path` below this folder, making the folders on the way.
  func write(_ contents: String, to path: String) throws {
    let file = appending(path: path)
    try FileManager.default.createDirectory(
      at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
    try contents.write(to: file, atomically: true, encoding: .utf8)
  }
}
