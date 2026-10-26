import CrampetEngine
import CrampetPrimitives
import CrampetProjects
import Foundation
import Testing

@testable import CrampetWorkspace

@MainActor
struct SessionListModelTests {
  @Test func opensWithTheProjectsSessions() async throws {
    let session = SessionSummary.sample()
    let listing = FakeListing([[session]])
    let model = SessionListModel(listing: listing)

    await model.open(try .fake)

    #expect(model.sessions == [session])
    #expect(model.failure == nil)
  }

  @Test func refreshingBeforeOpeningListsNothing() async {
    let listing = FakeListing([[.sample()]])
    let model = SessionListModel(listing: listing)

    await model.refresh()

    #expect(model.sessions.isEmpty)
    #expect(await listing.calls == 0)
  }

  @Test func aFailedReadKeepsTheListAndSaysWhy() async throws {
    let first = SessionSummary.sample()
    let listing = FakeListing([[first]])
    let model = SessionListModel(listing: listing)
    await model.open(try .fake)
    await listing.fail(with: CrampetError(code: .storageFailed, message: "locked"))

    await model.refresh()

    #expect(model.sessions == [first])
    #expect(model.failure?.code == .storageFailed)
  }

  @Test func aSlowEarlierReadDoesntOverwriteALaterOne() async throws {
    let older = SessionSummary.sample()
    let newer = SessionSummary.sample()
    let listing = FakeListing([[older], [newer, older]], delays: [.milliseconds(300), .zero])
    let model = SessionListModel(listing: listing)
    let project = try Project.fake

    async let slow: Void = model.open(project)
    try await Task.sleep(for: .milliseconds(100))
    await model.refresh()
    await slow

    #expect(model.sessions == [newer, older])
  }
}

/// Answers each call with the next canned list, after its delay.
private actor FakeListing: SessionListing {
  private let answers: [[SessionSummary]]
  private let delays: [Duration]
  private var failure: CrampetError?
  private(set) var calls = 0

  init(_ answers: [[SessionSummary]], delays: [Duration] = []) {
    self.answers = answers
    self.delays = delays
  }

  func fail(with error: CrampetError) {
    failure = error
  }

  func sessions(of project: Project, limit: Int) async throws -> [SessionSummary] {
    let call = calls
    calls += 1
    // Chosen before the delay, so a slow call keeps the answer it was asked for.
    let answer = answers[min(call, answers.count - 1)]
    if call < delays.count { try await Task.sleep(for: delays[call]) }
    if let failure { throw failure }
    return answer
  }
}

extension SessionSummary {
  fileprivate static func sample() -> SessionSummary {
    SessionSummary(
      id: SessionID(), kind: .run, state: .completed, startedAt: .now, endedAt: .now, run: RunID())
  }
}
