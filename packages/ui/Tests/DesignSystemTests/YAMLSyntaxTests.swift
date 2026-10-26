import Testing

@testable import CrampetDesignSystem

struct YAMLSyntaxTests {
  private func tokens(_ text: String) -> [String] {
    YAMLSyntax.tokens(in: text).map { "\($0.kind):\(text[$0.range])" }
  }

  @Test func keysAndTheirValues() {
    #expect(tokens("crampet: 0\n") == ["key:crampet", "value:0"])
    #expect(tokens("  - id: s1") == ["key:id", "string:s1"])
    #expect(
      tokens("name: Sign in with a one-time code") == [
        "key:name", "string:Sign in with a one-time code",
      ])
    #expect(tokens("steps:") == ["key:steps"])
    #expect(
      tokens("    clearState: true # why") == [
        "key:clearState", "value:true", "comment:# why",
      ])
  }

  @Test func flowCollectionsKeepPlainValuesUncoloured() {
    #expect(tokens("tags: [smoke, auth]") == ["key:tags"])
    #expect(
      tokens(#"    selector: { id: "welcome.signIn" }"#) == [
        "key:selector", "key:id", #"string:"welcome.signIn""#,
      ])
    #expect(
      tokens(#"    selector: { role: button, label: "Go" }"#) == [
        "key:selector", "key:role", "key:label", #"string:"Go""#,
      ])
  }

  @Test func quotesHideWhatLooksLikeSyntax() {
    #expect(
      tokens(#"note: "a: b # not a comment \" still""#) == [
        "key:note", #"string:"a: b # not a comment \" still""#,
      ])
    #expect(tokens("text: 'it''s'") == ["key:text", "string:'it''s'"])
    #expect(tokens(#"text: "unterminated"#) == ["key:text", #"string:"unterminated"#])
  }

  @Test func anApostropheInAPlainValueIsNotAQuote() {
    #expect(
      tokens("intent: Enter the test user's email") == [
        "key:intent", "string:Enter the test user's email",
      ])
    #expect(tokens("tags: [user's]") == ["key:tags"])
  }

  @Test func aURLIsAValueNotAKey() {
    #expect(tokens("link: http://example.com") == ["key:link", "string:http://example.com"])
  }
}
