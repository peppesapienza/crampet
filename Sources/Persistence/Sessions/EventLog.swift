import CrampetPrimitives
import Foundation

/// An event a session writes to its log. It redacts itself: it knows which of its strings are free
/// text that a secret's value can reach (an agent's note, a log line, an error message, a
/// snapshot), and the log calls `redactingSecrets` on every append, so no event is written
/// without it (boundary 7).
public protocol LoggedEvent: Codable, Sendable {
  /// With the value of each of `secrets` (by name) shown as `${secrets.NAME}` wherever it can
  /// appear, like `Snapshot.redactingSecrets`.
  func redactingSecrets(_ secrets: [String: String]) -> Self
}

/// A session's `events.ndjson`: append-only, one JSON object per line, the source of truth for
/// the session (docs/02-architecture.md §5). Each line is an `Entry`: its sequence number (from 1,
/// so it's also the line number), when it was appended and the event, in that order (D42):
/// `{"seq":1,"at":"2026-10-14T09:12:00Z","event":{…}}`. Times, the event's included, are
/// ISO-8601 in UTC, to the second.
///
/// One writer per session. A line is written in one call, so a crash leaves at most a torn last
/// line, without its newline: reading ignores it, and opening the log again cuts it off. Lines
/// aren't synced to disk one by one (a process crash doesn't lose what was written; a power cut
/// may lose the last few); `close` syncs.
public actor EventLog<Event: LoggedEvent> {
  /// Decoded only: the log writes its lines itself, to keep their keys in order.
  public struct Entry: Decodable, Sendable {
    public let seq: Int
    public let at: Date
    public let event: Event

    public init(seq: Int, at: Date, event: Event) {
      self.seq = seq
      self.at = at
      self.event = event
    }
  }

  public nonisolated let url: URL
  /// Values to redact from every event, by secret name.
  private let secrets: [String: String]
  private var handle: FileHandle?
  /// The next line's number.
  private var seq: Int
  /// Where the next line starts: a failed append is cut back to it.
  private var end: UInt64
  private let encoder: JSONEncoder
  private let decoder = JSONDecoder.sessionFiles

  /// Opens the log at `url` to append to it, creating it and its folder if needed. A torn last
  /// line, left by a crash, is cut off; numbering goes on from the last whole line.
  ///
  /// - Parameter secrets: values to redact from every event, by secret name.
  /// - Throws: `STORAGE_FAILED` when the log can't be opened or its last line isn't an entry.
  public init(at url: URL, redacting secrets: [String: String] = [:]) throws {
    self.url = url
    self.secrets = secrets
    encoder = JSONEncoder()
    // Never `.prettyPrinted`: an entry is one line. Sorted keys make the same event the same text.
    encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
    encoder.dateEncodingStrategy = .iso8601
    let lines = try Self.storing("open", url) {
      let (manager, path) = (FileManager.default, url.path(percentEncoded: false))
      if !manager.fileExists(atPath: path) {
        try manager.createDirectory(
          at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        guard manager.createFile(atPath: path, contents: nil) else {
          throw CocoaError(.fileWriteUnknown)
        }
      }
      return try NDJSONLines(at: url)
    }
    seq =
      if lines.whole.isEmpty {
        1
      } else {
        try lines.entry(EntryNumber.self, on: lines.whole.count).seq + 1
      }
    let end = UInt64(lines.wholeLength)
    self.end = end
    handle = try Self.storing("open", url) {
      let handle = try FileHandle(forWritingTo: url)
      // Cuts off a torn last line, if there is one, and moves to the end.
      try handle.truncate(atOffset: end)
      return handle
    }
  }

  /// Appends `event`, redacted, as the next line.
  ///
  /// - Returns: the entry as a replay reads it, times to the second, so what's shown live is what
  ///   a replay shows.
  /// - Throws: `STORAGE_FAILED` when it can't be written (nothing of it stays in the log), or
  ///   the log is closed; `INTERNAL` when the event can't be encoded or decoded back.
  @discardableResult
  public func append(_ event: Event, at date: Date = .now) throws -> Entry {
    guard let handle else {
      throw CrampetError(code: .storageFailed, message: "The event log \(url.path) is closed")
    }
    var line = Data(#"{"seq":\#(seq),"at":"#.utf8)
    let entry: Entry
    do {
      line += try encoder.encode(date)
      line += Data(#","event":"#.utf8)
      line += try encoder.encode(event.redactingSecrets(secrets))
      line += Data("}".utf8)
      entry = try decoder.decode(Entry.self, from: line)
    } catch {
      throw CrampetError(
        code: .internal, message: "Couldn't encode event \(seq) of \(url.path): \(error)")
    }
    line.append(NDJSONLines.newline)
    do {
      try handle.write(contentsOf: line)
    } catch {
      // Leave no part of the line, or the next append would follow a torn line.
      try? handle.truncate(atOffset: end)
      throw Self.storageFailed("append to", url, error)
    }
    seq += 1
    end += UInt64(line.count)
    return entry
  }

  /// Syncs the log to disk and closes it; appending afterwards fails.
  public func close() throws {
    guard let handle else { return }
    self.handle = nil
    try Self.storing("close", url) {
      try handle.synchronize()
      try handle.close()
    }
  }

  /// The entries of the log at `url` from number `seq` on, in order. A torn last line (being
  /// written, or left by a crash) isn't one.
  ///
  /// - Throws: `STORAGE_FAILED` when the log can't be read, or a whole line from `seq` on isn't
  ///   the entry its position says.
  public static func entries(at url: URL, from seq: Int = 1) throws -> [Entry] {
    let lines = try storing("read", url) { try NDJSONLines(at: url) }
    return try stride(from: max(seq, 1), through: lines.whole.count, by: 1).map {
      try lines.entry(Entry.self, on: $0)
    }
  }

  private static func storageFailed(_ action: String, _ url: URL, _ error: any Error)
    -> CrampetError
  {
    CrampetError(
      code: .storageFailed,
      message: "Couldn't \(action) the event log \(url.path): \(error.localizedDescription)")
  }

  /// Runs `operation`, its errors `STORAGE_FAILED`.
  private static func storing<T>(_ action: String, _ url: URL, _ operation: () throws -> T)
    throws -> T
  {
    do {
      return try operation()
    } catch {
      throw storageFailed(action, url, error)
    }
  }
}

/// Shows the log's file, never the secrets it redacts.
extension EventLog: CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
  public nonisolated var description: String { "EventLog(\(url.path))" }
  public nonisolated var debugDescription: String { description }
  public nonisolated var customMirror: Mirror { Mirror(self, children: ["url": url]) }
}

extension EventLog.Entry: Equatable where Event: Equatable {}
extension EventLog.Entry: Hashable where Event: Hashable {}

extension JSONDecoder {
  /// Reads what `EventLog` writes.
  fileprivate static var sessionFiles: JSONDecoder {
    let decoder = JSONDecoder()
    decoder.dateDecodingStrategy = .iso8601
    return decoder
  }
}

/// A line of the log: an entry, numbered.
private protocol NumberedLine: Decodable {
  var seq: Int { get }
}

extension EventLog.Entry: NumberedLine {}

/// Just an entry's number, read without decoding its event.
private struct EntryNumber: NumberedLine {
  let seq: Int
}

/// A log file's whole lines, each without its newline. After them comes nothing, or a line that
/// was being written.
private struct NDJSONLines {
  static let newline = UInt8(ascii: "\n")

  let url: URL
  let whole: [Data]
  /// The bytes the whole lines take, newlines included.
  let wholeLength: Int
  private let decoder = JSONDecoder.sessionFiles

  init(at url: URL) throws {
    self.url = url
    let data = try Data(contentsOf: url, options: .mappedIfSafe)
    var parts = data.split(separator: Self.newline, omittingEmptySubsequences: false)
    wholeLength = data.count - parts.removeLast().count
    whole = parts
  }

  /// Line `number` (from 1), which must be the entry numbered so.
  func entry<Line: NumberedLine>(_ type: Line.Type, on number: Int) throws -> Line {
    let line: Line
    do {
      line = try decoder.decode(Line.self, from: whole[number - 1])
    } catch {
      throw CrampetError(
        code: .storageFailed, message: "Line \(number) of \(url.path) isn't an event: \(error)")
    }
    guard line.seq == number else {
      throw CrampetError(
        code: .storageFailed, message: "Line \(number) of \(url.path) is numbered \(line.seq)",
        hint: "An event log is only appended to by its session; was it edited?")
    }
    return line
  }
}
