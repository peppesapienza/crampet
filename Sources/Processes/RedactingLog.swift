import CrampetPrimitives
import Foundation

/// A child's output on its way to a log file, with secrets' values redacted (boundary 7).
///
/// Output arrives in chunks that can split a value, so only whole lines are redacted and written;
/// the rest waits for its newline. A value spanning lines isn't caught.
struct RedactingLog {
  /// A line this long is written without waiting for its end, so a child that never prints a
  /// newline can't grow the buffer without bound. A value it splits isn't caught.
  static let maxLineLength = 1 << 20

  private let redaction: SecretRedaction
  private var pending = Data()

  init(_ redaction: SecretRedaction) {
    self.redaction = redaction
  }

  /// Takes the next chunk and returns what can be written now: its whole lines, redacted.
  mutating func write(_ chunk: some DataProtocol) -> Data {
    pending.append(contentsOf: chunk)
    guard let newline = pending.lastIndex(of: UInt8(ascii: "\n")) else {
      return pending.count >= Self.maxLineLength ? finish() : Data()
    }
    let lines = pending[...newline]
    pending = Data(pending[pending.index(after: newline)...])
    return redacted(lines)
  }

  /// What's left once the child's output has ended: its last line, redacted.
  mutating func finish() -> Data {
    defer { pending = Data() }
    return redacted(pending)
  }

  private func redacted(_ bytes: Data) -> Data {
    Data(redaction.redacting(String(decoding: bytes, as: UTF8.self)).utf8)
  }
}
