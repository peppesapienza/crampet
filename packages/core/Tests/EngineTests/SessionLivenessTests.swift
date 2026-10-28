import Foundation
import Testing

@testable import CrampetEngine

/// ADR-0016: a session whose log has no end is lost when its lock is free, or, for one without a
/// lock, when its log has been quiet for an hour.
struct SessionLivenessTests {
  static let written = SessionEventTests.start

  @Test func aHeldLockIsAliveHoweverQuietTheLog() {
    let now = Self.written + 30 * 86_400

    #expect(SessionLiveness(lock: .held, lastWrite: Self.written, now: now) == .live)
  }

  @Test func aLockItCantReadIsAliveHoweverQuietTheLog() {
    let now = Self.written + 30 * 86_400

    #expect(SessionLiveness(lock: .unreadable, lastWrite: Self.written, now: now) == .live)
  }

  @Test func aFreeLockIsLostAtOnce() {
    let now = Self.written + 2

    #expect(
      SessionLiveness(lock: .free, lastWrite: Self.written, now: now)
        == .abandoned(lastWrite: Self.written))
  }

  @Test func aFreeLockWithoutALogIsLostAsOfNow() {
    #expect(
      SessionLiveness(lock: .free, lastWrite: nil, now: Self.written)
        == .abandoned(lastWrite: Self.written))
  }

  @Test func withoutALockAnHourOfQuietIsLost() {
    let limit = SessionLiveness.quietLimit

    #expect(
      SessionLiveness(lock: .unknown, lastWrite: Self.written, now: Self.written + limit) == .live)
    #expect(
      SessionLiveness(lock: .unknown, lastWrite: Self.written, now: Self.written + limit + 1)
        == .abandoned(lastWrite: Self.written))
  }

  @Test func withoutALockOrALogNothingSaysItIsLost() {
    #expect(SessionLiveness(lock: .unknown, lastWrite: nil, now: Self.written) == .live)
  }

  @Test func aLogWrittenInTheFutureIsAlive() {
    // A clock set back: the age is negative.
    #expect(
      SessionLiveness(lock: .unknown, lastWrite: Self.written + 7200, now: Self.written) == .live)
  }
}
