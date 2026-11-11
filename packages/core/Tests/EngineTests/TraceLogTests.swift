import CrampetAgentTools
import CrampetPersistence
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetEngine

/// `TraceLog`: tool calls log, turns write `trace.json`, and a restart starts both over.
struct TraceLogTests {
  @Test func loggingLeavesTheFileToTheTurnsSave() async throws {
    try await withTraceLog { trace, folder in
      trace.record(user: "Tap the second item")
      try await trace.log()
      #expect(!FileManager.default.fileExists(atPath: folder.trace.path(percentEncoded: false)))

      try await trace.save()
      #expect(try folder.readTrace().entries.count == 1)
    }
  }

  @Test func savingWritesTheTraceEvenWithNothingNewToLog() async throws {
    try await withTraceLog { trace, folder in
      trace.record(user: "Tap the second item")
      try await trace.log()
      try await trace.save()
      #expect(try folder.readTrace().entries.count == 1)
    }
  }

  @Test func restartingWritesOnlyTheNewRecording() async throws {
    try await withTraceLog { trace, folder in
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

  private func withTraceLog(
    _ body: (TraceLog, SessionFolder) async throws -> Void
  ) async throws {
    let id = SessionID()
    let folder = SessionFolder(
      url: FileManager.default.temporaryDirectory.appending(path: id.description))
    try FileManager.default.createDirectory(at: folder.url, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder.url) }
    let session = try LiveSession(id: id, folder: folder, secrets: [:])
    try await body(
      TraceLog(recorder: TraceRecorder(scope: SecretScope()), session: session), folder)
  }
}
