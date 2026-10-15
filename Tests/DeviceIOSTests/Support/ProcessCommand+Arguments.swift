import Foundation
import Testing

@testable import CrampetProcesses

extension ProcessCommand {
  /// The argument after `flag`: `-derivedDataPath <path>` → `<path>`.
  func argument(after flag: String) throws -> String {
    try #require(arguments.firstIndex(of: flag).map { arguments[$0 + 1] })
  }
}
