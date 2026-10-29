import CrampetExecution
import CrampetFlows
import CrampetPrimitives
import Testing

struct EvidenceFileNameTests {
  @Test func readsAStepsPositionAndPathWithItsCalls() throws {
    let name = try #require(EvidenceFile.Name(path: "pay.card/001-s1~s3.snapshot.json"))

    #expect(name.flowID == "pay.card")
    #expect(name.attempt == 1)
    #expect(name.position == 1)
    #expect(name.step == StepPath(rawValue: "s1/s3"))
    #expect(name.kind == .step)
    #expect(name.format == .snapshot)
  }

  @Test func readsWhereTheRunStoppedAndARetrysFolder() throws {
    let screenshot = try #require(EvidenceFile.Name(path: "pay.card@2/divergence.png"))
    let crash = try #require(EvidenceFile.Name(path: "pay.card/crash.ips"))

    #expect(screenshot.attempt == 2)
    #expect(screenshot.kind == .divergence)
    #expect(screenshot.format == .screenshot)
    #expect(screenshot.step == nil && screenshot.position == nil)
    #expect(crash.kind == .crash)
    #expect(crash.format == .crashReport)
  }

  @Test(arguments: [
    "driver.log", "pay.card/notes.txt", "pay.card/s1.png", "pay.card/01-s1.png",
    "pay.card/000-s1.png", "pay.card@0/001-s1.png", "a/b/001-s1.png", "/001-s1.png",
  ])
  func aPathD30DoesntNameHasNoName(_ path: String) {
    #expect(EvidenceFile.Name(path: path) == nil)
  }
}
