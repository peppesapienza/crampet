import Testing

@testable import CrampetFeatures

/// The Author screen's words for what the session's log holds.
struct AuthoringPresentationTests {
  @Test func theModelDropsOnlyALeadingClaude() {
    #expect("claude-sonnet-5-5".shortModel == "sonnet-5-5")
    #expect("my-claude-model".shortModel == "my-claude-model")
  }

  @Test func anExcerptIsTheFirstLineCut() {
    #expect("The default one".excerpt == "The default one")
    #expect("  The default one\n".excerpt == "The default one")
    #expect("First\nSecond".excerpt == "First…")
    #expect(String(repeating: "a", count: 80).excerpt == String(repeating: "a", count: 59) + "…")
  }
}
