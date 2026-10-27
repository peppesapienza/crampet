import Foundation
import Testing

@testable import CrampetWorkspace

struct FrameRateTests {
  let start = Date(timeIntervalSince1970: 1_000)

  @Test func needsTwoFramesToSayAnything() {
    var rate = FrameRate()
    #expect(rate.perSecond == nil)

    rate.record(start)

    #expect(rate.perSecond == nil)
  }

  @Test func countsTheIntervalsBetweenCaptures() {
    var rate = FrameRate()

    for frame in 0..<9 { rate.record(start + Double(frame) * 0.125) }

    #expect(rate.perSecond == 8)
  }

  @Test func forgetsWhatIsOlderThanItsWindow() {
    var rate = FrameRate()
    for frame in 0..<8 { rate.record(start + Double(frame) * 0.1) }

    // A stall, then a slow stream: the quick frames before it no longer count.
    rate.record(start + 10)
    rate.record(start + 11)

    #expect(rate.perSecond == 1)
  }
}
