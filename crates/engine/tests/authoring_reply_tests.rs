//! `AuthoringReplyTests.swift`.

use crampet_engine::AuthoringReply;

#[test]
fn allow_once_confirms_the_dangerous_labels() {
    assert_eq!(
        AuthoringReply::allow_once(),
        AuthoringReply::Answer {
            answer: "Yes, go ahead.".to_owned(),
            confirming: true
        }
    );
}

#[test]
fn decline_without_a_reason_says_no() {
    for reason in [None, Some(""), Some("  \n")] {
        assert_eq!(
            AuthoringReply::decline(reason),
            AuthoringReply::answer("No, don't do that."),
            "{reason:?}"
        );
    }
}

#[test]
fn decline_gives_the_reason_so_the_operator_can_find_another_way() {
    assert_eq!(
        AuthoringReply::decline(Some(" Use the test account instead\n")),
        AuthoringReply::Answer {
            answer: "No. Use the test account instead".to_owned(),
            confirming: false
        }
    );
}
