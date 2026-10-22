import CrampetEngine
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

  func boot(pacing: SessionReplay.Pacing = .immediate) -> SessionReplay {
    .fixture("boot-timeout", as: session, pacing: pacing)
  }

  @Test func streamsEveryEntryInOrder() async throws {
    let entries = try await entries(boot())
    #expect(entries.map(\.seq) == [1, 2, 3, 4])
    #expect(entries.first?.event == .stateChanged(state: .queued, error: nil))
  }

  @Test func startsAtTheNumberAsked() async throws {
    #expect(try await entries(boot(), from: 3).map(\.seq) == [3, 4])
    #expect(try await entries(boot(), from: 5).isEmpty)
  }

  @Test func recordedPacingYieldsTheSameEntriesWithGapsCapped() async throws {
    let paced = boot(pacing: .recorded(maxGap: .milliseconds(1)))
    let clock = ContinuousClock()
    let start = clock.now
    let entries = try await entries(paced)
    #expect(clock.now - start < .seconds(10), "The 4-minute gap in the log wasn't capped")
    #expect(entries == (try await self.entries(boot())))
  }

  @Test func stopsPacingWhenTheReaderStops() async throws {
    let paced = boot(pacing: .recorded(maxGap: .seconds(30)))
    let reader = Task { try await entries(paced) }
    reader.cancel()
    // A cancelled reader ends the stream rather than waiting out the gap.
    #expect(try await reader.value.count < 4)
  }

  @Test func aSessionItHasNoFolderForFailsTheStreamLikeTheEngineDoes() async throws {
    await #expect {
      try await entries(.fixture("boot-timeout", as: SessionID()))
    } throws: {
      ($0 as? CrampetError)?.code == .invalidArguments
    }
  }

  @Test func servesEachSessionFromItsOwnFolder() async throws {
    let other = SessionID()
    let replay = SessionReplay(
      folders: [
        session: SessionReplay.fixtureFolder("boot-timeout"),
        other: SessionReplay.fixtureFolder("cancelled-run"),
      ])

    #expect(try await entries(replay).count == 4)
    #expect(try await replay.events(other, from: 1).reduce(into: 0) { n, _ in n += 1 } > 4)
  }

  @Test func aMissingLogFailsTheStreamLikeTheEngineDoes() async throws {
    let replay = SessionReplay(folder: URL(filePath: "/nonexistent/session"), as: session)
    await #expect {
      try await entries(replay)
    } throws: {
      ($0 as? CrampetError)?.code == .storageFailed
    }
  }
}
