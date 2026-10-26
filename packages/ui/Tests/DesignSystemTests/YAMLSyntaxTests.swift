import Testing

@testable import CrampetDesignSystem

struct YAMLSyntaxTests {
  private func tokens(_ text: String) -> [String] {
    YAMLSyntax.tokens(in: text).map { "\($0.kind):\(text[$0.range])" }
  }

  @Test func keysStringsValuesAndComments() {
    #expect(tokens("crampet: 0\n") == ["key:crampet", "value:0"])
    #expect(tokens("  - id: s1") == ["key:id"])
    #expect(
      tokens(#"    selector: { id: "welcome.signIn" }"#) == [
        "key:selector", "key:id", #"string:"welcome.signIn""#,
      ])
    #expect(
      tokens("    clearState: true # why") == [
        "key:clearState", "value:true", "comment:# why",
      ])
    #expect(tokens("tags: [smoke, auth]") == ["key:tags"])
  }

  @Test func quotesHideWhatLooksLikeSyntax() {
    #expect(
      tokens(#"note: "a: b # not a comment \" still""#) == [
        "key:note", #"string:"a: b # not a comment \" still""#,
      ])
    #expect(tokens("text: 'it''s'") == ["key:text", "string:'it''s'"])
    #expect(tokens(#"text: "unterminated"#) == ["key:text", #"string:"unterminated"#])
  }

  @Test func aURLIsNotAKey() {
    #expect(tokens("link: http://example.com") == ["key:link"])
  }
}
