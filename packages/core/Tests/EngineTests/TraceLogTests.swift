import CrampetDevice
import CrampetPersistence
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetAgentTools
@testable import CrampetEngine

/// `TraceLog`: tool calls log, turns write `trace.json`, and a restart starts both over.
struct TraceLogTests {
  @Test func loggingLeavesTheFileToTheTurnsSave() async throws {
    try await withTraceLog { trace, _, folder in
      trace.record(user: "Tap the second item")
      try await trace.log()
      #expect(!FileManager.default.fileExists(atPath: folder.trace.path(percentEncoded: false)))

      try await trace.save()
      #expect(try folder.readTrace().entries.count == 1)
    }
  }

  @Test func savingWritesTheTraceEvenWithNothingNewToLog() async throws {
    try await withTraceLog { trace, _, folder in
      trace.record(user: "Tap the second item")
      try await trace.log()
      try await trace.save()
      #expect(try folder.readTrace().entries.count == 1)
    }
  }

  @Test func restartingWritesOnlyTheNewRecording() async throws {
    try await withTraceLog { trace, _, folder in
      trace.record(user: "Tap the first item")
      trace.record(user: "Go back")
      try await trace.save()
      await trace.restart()
      trace.record(user: "Tap the second item")
      try await trace.save()

      let entries = try folder.readTrace().entries
      #expect(entries.count == 1)
      guard case .user(_, "Tap the second item")? = entries.first else {
        Issue.record("Not the new recording: \(entries)")
        return
      }
    }
  }

  @Test func actionsKeepTheScreenTheyLeftAndARestartDoesNotReuseItsName() async throws {
    try await withTraceLog(screen: Data([1, 2, 3])) { trace, recorder, folder in
      recorder.record(try Self.action())
      recorder.record(try Self.action())
      try await trace.log()
      // Words alone leave the screen as it was.
      trace.record(user: "Again")
      try await trace.log()
      await trace.restart()
      recorder.record(try Self.action())
      try await trace.save()

      let events = try EventLog<SessionEvent>.entries(at: folder.events).map(\.event)
      let shape = events.map { event in
        switch event {
        case .traceAction: "action"
        case .artifactCreated(let path): path
        default: "\(event)"
        }
      }
      #expect(
        shape == ["action", "action", "walk~screens/001.jpg", "action", "walk~screens/002.jpg"])
      let first = try Data(contentsOf: folder.artifacts.appending(path: "walk~screens/001.jpg"))
      #expect(first == Data([1, 2, 3]))
    }
  }

  @Test func noPictureLogsNothing() async throws {
    try await withTraceLog { trace, recorder, folder in
      recorder.record(try Self.action())
      try await trace.log()
      let events = try EventLog<SessionEvent>.entries(at: folder.events).map(\.event)
      #expect(events.count == 1)
      #expect(!FileManager.default.fileExists(atPath: folder.artifacts.path(percentEncoded: false)))
    }
  }

  private static func action() throws -> InteractionTrace.Entry {
    .action(try InteractionTrace.Action(at: Date(), .hideKeyboard, outcome: .changed))
  }

  private func withTraceLog(
    screen: Data? = nil,
    _ body: (TraceLog, TraceRecorder, SessionFolder) async throws -> Void
  ) async throws {
    let id = SessionID()
    let folder = SessionFolder(
      url: FileManager.default.temporaryDirectory.appending(path: id.description))
    try FileManager.default.createDirectory(at: folder.url, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder.url) }
    let session = try LiveSession(id: id, folder: folder, secrets: [:])
    let recorder = TraceRecorder(scope: SecretScope())
    try await body(
      TraceLog(recorder: recorder, session: session) { _ in screen }, recorder, folder)
  }
}
