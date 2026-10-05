import CrampetPrimitives
import Foundation

extension FileManager {
  /// Creates `directory` and any missing parents.
  ///
  /// - Throws: `INTERNAL` when it can't.
  func ensureDirectory(at directory: URL) throws {
    do {
      try createDirectory(at: directory, withIntermediateDirectories: true)
    } catch {
      throw CrampetError(
        code: .internal,
        message: "Can't create \(directory.path): \(error.localizedDescription)")
    }
  }
}
