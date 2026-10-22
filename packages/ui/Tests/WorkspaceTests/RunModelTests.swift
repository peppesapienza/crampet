import CrampetEngine
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetWorkspace

@MainActor
struct RunModelTests {
  let session = SessionID()

  @Test func followsASessionToItsEnd() async {
    let model = RunModel(sessions: SessionReplay.fixture("boot-timeout", as: session))
    #expect(model.state.phase == .queued)

    await model.follow(session)

    #expect(model.state.phase == .error)
    #expect(model.state.outcome == .error)
    #expect(model.state.error?.code == .timeout)
    #expect(model.state.lastSeq == 4)
    #expect(model.failure == nil)
  }

  @Test func followingAgainResumesAfterTheLastEntry() async {
    let other = SessionID()
    let folder = SessionReplay.fixtureFolder("boot-timeout")
    let sessions = RecordingEvents(SessionReplay(folders: [session: folder, other: folder]))
    let model = RunModel(sessions: sessions)

    await model.follow(session)
    await model.follow(session)
    await model.follow(other)

    #expect(await sessions.requests.map(\.from) == [1, 5, 1])
    #expect(model.state.lastSeq == 4)
  }

  @Test func keepsWhyFollowingFailed() async {
    let model = RunModel(
      sessions: SessionReplay(folder: URL(filePath: "/nonexistent/session"), as: session))
    await model.follow(session)
    #expect(model.failure?.code == .storageFailed)
    #expect(model.state == RunViewState())
  }

  @Test func anUnknownSessionFailsFollowing() async {
    let model = RunModel(sessions: SessionReplay.fixture("boot-timeout", as: session))
    await model.follow(SessionID())
    #expect(model.failure?.code == .invalidArguments)
    #expect(model.state == RunViewState())
  }
}

/// Wraps another service and notes what was asked of it.
actor RecordingEvents: SessionEvents {
  let base: any SessionEvents
  private(set) var requests: [(session: SessionID, from: Int)] = []

  init(_ base: some SessionEvents) {
    self.base = base
  }

  func events(_ session: SessionID, from seq: Int) async
    -> AsyncThrowingStream<SessionEntry, any Error>
  {
    requests.append((session, seq))
    return await base.events(session, from: seq)
  }
}
