import CrampetPrimitives
import Foundation
import Testing

struct CrampetErrorTests {
  @Test func codableRoundTrip() throws {
    let errors = [
      CrampetError(
        code: .targetNotFound, message: "No element matches.", hint: "Check the identifier."),
      CrampetError(code: .timeout, message: "Timed out."),
    ]
    for error in errors {
      let data = try JSONEncoder().encode(error)
      #expect(try JSONDecoder().decode(CrampetError.self, from: data) == error)
    }
  }

  @Test func codeEncodesAsRawValue() throws {
    let error = CrampetError(code: .targetNotFound, message: "m")
    let json = try #require(String(data: JSONEncoder().encode(error), encoding: .utf8))
    #expect(json.contains(#""code":"TARGET_NOT_FOUND""#))
    #expect(!json.contains("hint"))
  }

  @Test func wrappingKeepsACrampetErrorAndDescribesAnyOther() {
    struct Other: Error, CustomStringConvertible {
      var description: String { "disk full" }
    }
    let crampet = CrampetError(code: .timeout, message: "Timed out.", hint: "Wait longer.")
    #expect(CrampetError(wrapping: crampet, code: .storageFailed) == crampet)
    #expect(
      CrampetError(wrapping: Other(), code: .storageFailed)
        == CrampetError(code: .storageFailed, message: "disk full"))
    #expect(CrampetError(wrapping: Other()).code == .internal)
  }

  @Test func rawValuesAreScreamingSnakeCase() {
    #expect(CrampetError.Code.targetNotFound.rawValue == "TARGET_NOT_FOUND")
    #expect(CrampetError.Code.agentBackendUnavailable.rawValue == "AGENT_BACKEND_UNAVAILABLE")
    for code in CrampetError.Code.allCases {
      #expect(
        code.rawValue.wholeMatch(of: /[A-Z]+(_[A-Z]+)*/) != nil, "\(code) -> \(code.rawValue)")
    }
  }
}
