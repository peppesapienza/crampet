import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetProcesses

struct RedactingLogTests {
  static let redaction = SecretRedaction(["PASSWORD": "hunter2"])

  @Test func aValueSplitAcrossChunksIsRedacted() {
    var log = RedactingLog(Self.redaction)
    var written = log.write(Data("t = 1.2s Type 'hun".utf8))
    #expect(written.isEmpty, "the line waits for its end")
    written += log.write(Data("ter2' into Application\nt = 1.3s Tap".utf8))
    written += log.finish()
    #expect(
      String(decoding: written, as: UTF8.self)
        == "t = 1.2s Type '${secrets.PASSWORD}' into Application\nt = 1.3s Tap")
  }

  @Test func wholeLinesAreWrittenAtOnce() {
    var log = RedactingLog(Self.redaction)
    let written = log.write(Data("one hunter2\ntwo\n".utf8))
    #expect(String(decoding: written, as: UTF8.self) == "one ${secrets.PASSWORD}\ntwo\n")
    #expect(log.finish().isEmpty)
  }

  @Test func aLineWithoutAnEndIsWrittenOnceItsTooLong() {
    var log = RedactingLog(Self.redaction)
    let written = log.write(Data(repeating: UInt8(ascii: "x"), count: RedactingLog.maxLineLength))
    #expect(written.count == RedactingLog.maxLineLength)
    #expect(log.finish().isEmpty)
  }

  @Test func aStartedProcessesLogIsRedacted() async throws {
    let log = FileManager.default.temporaryDirectory.appending(path: "crampet-\(UUID()).log")
    defer { try? FileManager.default.removeItem(at: log) }

    let child = try await ProcessRunner().start(
      ProcessCommand(
        URL(filePath: "/bin/sh"), ["-c", "printf 'Type hun'; sleep 0.2; printf 'ter2\\nlast'"]),
      output: log, redacting: Self.redaction)
    #expect(await child.waitForExit() == 0)
    #expect(try String(contentsOf: log, encoding: .utf8) == "Type ${secrets.PASSWORD}\nlast")
  }
}
