import CrampetPrimitives
import Foundation
import Testing

/// Ids wrapping a UUID encode as its string, as the ids wrapping a string do.
struct IdentifierTests {
  @Test func uuidIDsEncodeAsTheirString() throws {
    let run = RunID()
    let session = SessionID()

    let encoded = try JSONEncoder().encode([run.description: session])

    #expect(
      String(decoding: encoded, as: UTF8.self)
        == #"{"\#(run.description)":"\#(session.description)"}"#)
    #expect(
      try JSONDecoder().decode([String: SessionID].self, from: encoded)[run.description] == session)
    #expect(try JSONDecoder().decode(RunID.self, from: Data(#""\#(run)""#.utf8)) == run)
  }

  @Test func uuidIDsRejectAnythingElse() {
    #expect(throws: DecodingError.self) {
      try JSONDecoder().decode(SessionID.self, from: Data(#""../elsewhere""#.utf8))
    }
  }
}
