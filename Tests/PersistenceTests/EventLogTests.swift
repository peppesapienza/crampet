import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetPersistence

/// A session's events, as Engine's `SessionEvent` will be: a `Codable` enum.
enum TestEvent: LoggedEvent, Hashable {
  case started(flow: String)
  case note(String)
  case finished(passed: Bool)

  func redactingSecrets(_ secrets: [String: String]) -> TestEvent {
    guard case .note(let text) = self else { return self }
    return .note(
      secrets.reduce(text) { $0.replacing($1.value, with: "${secrets.\($1.key)}") })
  }
}

struct EventLogTests {
  typealias Log = EventLog<TestEvent>

  static let events: [TestEvent] = [
    .started(flow: "auth.sign-in-open-settings"), .note("s1 passed"), .note("s2 passed"),
    .note("line\nbreaks and \"quotes\" stay on one line"), .finished(passed: true),
  ]
  static let start = Date(timeIntervalSinceReferenceDate: 813_661_920.123_456_7)

  @Test func readsBackWhatItWroteFromAnyNumber() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "session/events.ndjson")
      let log = try Log(at: url)
      var written: [Log.Entry] = []
      for (index, event) in Self.events.enumerated() {
        written.append(try await log.append(event, at: Self.start + Double(index)))
      }
      try await log.close()

      #expect(written.map(\.seq) == [1, 2, 3, 4, 5])
      #expect(written.map(\.event) == Self.events)
      #expect(try Log.entries(at: url) == written)
      #expect(try Log.entries(at: url, from: 0) == written)
      #expect(try Log.entries(at: url, from: 4) == Array(written[3...]))
      #expect(try Log.entries(at: url, from: 6).isEmpty)
    }
  }

  @Test func writesOneEntryPerLine() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "events.ndjson")
      let log = try Log(at: url)
      var entries: [Log.Entry] = []
      for event in Self.events { entries.append(try await log.append(event, at: Self.start)) }

      let text = try String(contentsOf: url, encoding: .utf8)
      #expect(text.hasSuffix("\n"))
      // An entry comes back as it reads back: its time to the second.
      #expect(entries[0].at == Date(timeIntervalSinceReferenceDate: 813_661_920))
      let lines = text.split(separator: "\n")
      #expect(lines.count == Self.events.count)
      #expect(
        lines[1]
          == #"{"seq":2,"at":"2026-10-14T09:12:00Z","event":{"note":{"_0":"s1 passed"}}}"#)
    }
  }

  /// A crash mid-append leaves a line without its newline: reading skips it, and the session
  /// that opens the log again cuts it off and numbers on from the last whole line.
  @Test func survivesATornLastLine() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "events.ndjson")
      let log = try Log(at: url)
      for event in Self.events.prefix(3) { try await log.append(event, at: Self.start) }
      try await log.close()
      let handle = try FileHandle(forWritingTo: url)
      try handle.seekToEnd()
      try handle.write(
        contentsOf: Data(#"{"seq":4,"at":"2026-10-14T09:12:01Z","event":{"no"#.utf8))
      try handle.close()

      let before = try Log.entries(at: url)
      #expect(before.map(\.event) == Array(Self.events.prefix(3)))

      let reopened = try Log(at: url)
      let next = try await reopened.append(.finished(passed: false), at: Self.start)
      try await reopened.close()

      #expect(next.seq == 4)
      #expect(try Log.entries(at: url) == before + [next])
      #expect(try Log.entries(at: url, from: 4) == [next])
    }
  }

  @Test func opensALogThatHasOnlyATornLine() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "events.ndjson")
      try Data(#"{"seq":1,"at""#.utf8).write(to: url)

      #expect(try Log.entries(at: url).isEmpty)
      let log = try Log(at: url)
      #expect(try await log.append(.note("first"), at: Self.start).seq == 1)
      #expect(try Log.entries(at: url).map(\.event) == [.note("first")])
    }
  }

  @Test func appendsAfterTheLastEntryWhenReopened() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "events.ndjson")
      let first = try Log(at: url)
      try await first.append(.started(flow: "a"), at: Self.start)
      try await first.close()

      let second = try Log(at: url)
      try await second.append(.finished(passed: true), at: Self.start)

      #expect(try Log.entries(at: url).map(\.seq) == [1, 2])
    }
  }

  @Test func redactsEveryEventBeforeWritingIt() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "events.ndjson")
      let log = try Log(at: url, redacting: ["TEST_USER_PASSWORD": "hunter2"])

      let entry = try await log.append(.note("typed hunter2 into signIn.password"))

      #expect(entry.event == .note("typed ${secrets.TEST_USER_PASSWORD} into signIn.password"))
      #expect(try Log.entries(at: url) == [entry])
      #expect(try !String(contentsOf: url, encoding: .utf8).contains("hunter2"))
      var dumped = ""
      dump(log, to: &dumped)
      #expect(!"\(log) \(String(reflecting: log)) \(dumped)".contains("hunter2"))
    }
  }

  @Test func refusesALogWhoseLinesArentItsEntries() async throws {
    try await withTemporaryFolder { folder in
      let url = folder.appending(path: "events.ndjson")
      let log = try Log(at: url)
      try await log.append(.started(flow: "a"), at: Self.start)
      try await log.close()
      let first = try String(contentsOf: url, encoding: .utf8)

      // A line out of place, and a line that isn't an entry.
      try (first + first).write(to: url, atomically: true, encoding: .utf8)
      await expectCode(.storageFailed) { _ = try Log.entries(at: url) }
      await expectCode(.storageFailed) { _ = try Log(at: url) }
      await expectCode(.storageFailed) { _ = try Log.entries(at: url, from: 2) }

      try (first + "not json\n").write(to: url, atomically: true, encoding: .utf8)
      await expectCode(.storageFailed) { _ = try Log.entries(at: url) }
      // Lines before the first one asked for aren't decoded.
      #expect(try Log.entries(at: url, from: 3).isEmpty)
    }
  }

  @Test func aClosedLogTakesNoMoreEvents() async throws {
    try await withTemporaryFolder { folder in
      let log = try Log(at: folder.appending(path: "events.ndjson"))
      try await log.close()
      try await log.close()

      await expectCode(.storageFailed) { try await log.append(.note("late")) }
    }
  }

  @Test func aMissingLogCantBeRead() async {
    await expectCode(.storageFailed) {
      _ = try Log.entries(at: URL(filePath: "/nonexistent/\(UUID())/events.ndjson"))
    }
  }
}
