import CrampetEngine
import CrampetPersistence
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetWorkspace

/// The replay service on the log of a run whose simulator didn't boot: four entries, minutes
/// apart in the log.
struct SessionReplayTests {
  let session = SessionID()

  func entries(_ replay: SessionReplay, from seq: Int = 1) async throws -> [SessionEntry] {
    try await replay.events(session, from: seq).reduce(into: []) { $0.append($1) }
  }

  @Test func streamsEveryEntryInOrder() async throws {
    let entries = try await entries(.fixture("boot-timeout"))
    #expect(entries.map(\.seq) == [1, 2, 3, 4])
    #expect(entries.first?.event == .stateChanged(state: .queued, error: nil))
  }

  @Test func startsAtTheNumberAsked() async throws {
    #expect(try await entries(.fixture("boot-timeout"), from: 3).map(\.seq) == [3, 4])
    #expect(try await entries(.fixture("boot-timeout"), from: 5).isEmpty)
  }

  @Test func recordedPacingYieldsTheSameEntriesWithGapsCapped() async throws {
    let paced = SessionReplay.fixture("boot-timeout", pacing: .recorded(maxGap: .milliseconds(1)))
    let clock = ContinuousClock()
    let start = clock.now
    let entries = try await entries(paced)
    #expect(clock.now - start < .seconds(10), "The 4-minute gap in the log wasn't capped")
    #expect(entries == (try await self.entries(.fixture("boot-timeout"))))
  }

  @Test func stopsPacingWhenTheReaderStops() async throws {
    let paced = SessionReplay.fixture("boot-timeout", pacing: .recorded(maxGap: .seconds(30)))
    let reader = Task { try await entries(paced) }
    reader.cancel()
    // A cancelled reader ends the stream rather than waiting out the gap.
    #expect(try await reader.value.count < 4)
  }

  @Test func aMissingLogFailsTheStreamLikeTheEngineDoes() async throws {
    let replay = SessionReplay(folder: URL(filePath: "/nonexistent/session"))
    await #expect {
      try await entries(replay)
    } throws: {
      ($0 as? CrampetError)?.code == .storageFailed
    }
  }
}
