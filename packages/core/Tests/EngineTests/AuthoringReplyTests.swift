import CrampetEngine
import Testing

struct AuthoringReplyTests {
  @Test func allowOnceConfirmsTheDangerousLabels() {
    #expect(AuthoringReply.allowOnce == .answer("Yes, go ahead.", confirming: true))
  }

  @Test(arguments: [nil, "", "  \n"])
  func declineWithoutAReasonSaysNo(reason: String?) {
    #expect(AuthoringReply.decline(reason: reason) == .answer("No, don't do that."))
  }

  @Test func declineGivesTheReasonSoTheOperatorCanFindAnotherWay() {
    #expect(
      AuthoringReply.decline(reason: " Use the test account instead\n")
        == .answer("No. Use the test account instead", confirming: false))
  }
}
