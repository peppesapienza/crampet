import Foundation

extension JSONEncoder {
  /// Writes a session's files: the event log and evidence snapshots. Never `.prettyPrinted`: an
  /// entry is one line, and so is a snapshot's element (D65). Sorted keys make the same value the
  /// same text.
  static var sessionFiles: JSONEncoder {
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
    encoder.dateEncodingStrategy = .iso8601
    return encoder
  }
}

extension JSONDecoder {
  /// Reads what `JSONEncoder.sessionFiles` writes.
  static var sessionFiles: JSONDecoder {
    let decoder = JSONDecoder()
    decoder.dateDecodingStrategy = .iso8601
    return decoder
  }
}
