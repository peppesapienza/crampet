import CryptoKit
import Foundation

extension Digest {
  static var shortHexLength: Int { 16 }

  /// Lowercase hex, as `shasum` prints a digest.
  var hex: String { map { String(format: "%02x", $0) }.joined() }

  /// The first 16 hex digits: enough to tell builds and checkouts apart.
  var shortHex: String { String(hex.prefix(Self.shortHexLength)) }
}
