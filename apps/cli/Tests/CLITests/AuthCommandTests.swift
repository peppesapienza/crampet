import ArgumentParser
import Testing

@testable import crampet

struct AuthCommandTests {
  @Test func anAssignmentSplitsAtItsFirstEquals() throws {
    let parsed = try AuthCommand.Env.Set.parse("ANTHROPIC_BASE_URL=https://gw?a=b")
    #expect(parsed.name == "ANTHROPIC_BASE_URL" && parsed.value == "https://gw?a=b")
  }

  @Test func aNameAloneHasNoValueAndAnEmptyOneIsEmpty() throws {
    #expect(try AuthCommand.Env.Set.parse("AWS_SECRET_ACCESS_KEY").value == nil)
    #expect(try AuthCommand.Env.Set.parse("AWS_REGION=").value == "")
  }

  @Test(arguments: ["", "=value"])
  func anAssignmentWithoutANameIsRefused(_ assignment: String) {
    #expect(throws: ValidationError.self) { try AuthCommand.Env.Set.parse(assignment) }
  }
}
