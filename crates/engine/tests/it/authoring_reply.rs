use crampet_engine::AuthoringReply;

#[test]
fn the_canned_replies_confirm_a_dangerous_tap_only_when_allowing_it() {
    // Given each canned reply, and what it should say
    let declined = "No, don't do that.";
    for (name, reply, answer, confirming) in [
        (
            "allow once",
            AuthoringReply::allow_once(),
            "Yes, go ahead.",
            true,
        ),
        ("no reason", AuthoringReply::decline(None), declined, false),
        (
            "empty reason",
            AuthoringReply::decline(Some("")),
            declined,
            false,
        ),
        (
            "blank reason",
            AuthoringReply::decline(Some("  \n")),
            declined,
            false,
        ),
        (
            "a reason, so the operator can find another way",
            AuthoringReply::decline(Some(" Use the test account instead\n")),
            "No. Use the test account instead",
            false,
        ),
    ] {
        // When / then the reply reads as expected
        let expected = AuthoringReply::Answer {
            answer: answer.to_owned(),
            confirming,
        };
        assert_eq!(reply, expected, "{name}");
    }
}
