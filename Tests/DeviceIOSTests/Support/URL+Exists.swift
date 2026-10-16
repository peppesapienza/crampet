import Foundation

extension URL {
  /// Whether a file or folder is at this path.
  var exists: Bool { FileManager.default.fileExists(atPath: path(percentEncoded: false)) }
}
