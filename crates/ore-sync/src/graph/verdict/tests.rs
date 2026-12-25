use std::time::Duration;

use super::*;

fn answer(status: u16, code: &str) -> Response {
    let body = format!(r#"{{"error":{{"code":"{code}","message":" detail "}}}}"#).into_bytes();
    Response { status, content_type: None, retry_after: None, body }
}

fn judged(status: u16, code: &str) -> Verdict {
    judge(&answer(status, code))
}

fn told(why: &str) -> String {
    why.to_owned()
}

#[test]
fn what_graph_keeps_nothing_of_or_forgot_says_so() {
    let empty = Response { status: 204, content_type: None, retry_after: None, body: Vec::new() };
    assert_eq!(judge(&empty), Verdict::Done);
    assert_eq!(judged(404, "ErrorItemNotFound"), Verdict::Missing);
    assert_eq!(judged(403, "ErrorCannotDeleteObject"), Verdict::Missing, "deleted already");
    for (status, code) in
        [(410, "Gone"), (400, "SyncStateNotFound"), (404, "syncStateInvalid"), (400, "resyncRequired")]
    {
        assert_eq!(judged(status, code), Verdict::Expired, "{code}");
    }
}

#[test]
fn a_refusal_of_what_was_asked_is_told_from_one_that_passes() {
    assert_eq!(judged(400, "ErrorInvalidRequest"), Verdict::Refused(told("detail")));
    for code in ["ErrorAccessDenied", "ErrorSendAsDenied", "ErrorAccountSuspend"] {
        assert_eq!(judged(403, code), Verdict::Denied(told("detail")), "the account's or its own: {code}");
    }
    assert_eq!(judged(401, "InvalidAuthenticationToken"), Verdict::TokenRefused);
    for status in [409, 412, 423] {
        assert_eq!(judged(status, "ErrorIrresolvableConflict"), Verdict::InTheWay(told("detail")), "{status}");
    }
    for status in [408, 500, 502, 503, 504] {
        assert_eq!(judged(status, "ServiceUnavailable"), Verdict::Failed(status));
    }
    assert_eq!(judged(429, "ApplicationThrottled"), Verdict::Throttled);
    assert_eq!(judged(509, "BandwidthLimitExceeded"), Verdict::Throttled);
    let busy = Response { retry_after: Some(Duration::from_secs(5)), ..answer(503, "ServiceUnavailable") };
    assert_eq!(judge(&busy), Verdict::Throttled, "it says when to come back");
}

#[test]
fn a_full_mailbox_is_no_server_out_of_order() {
    for (status, code) in [(507, "InsufficientStorage"), (403, "ErrorQuotaExceeded")] {
        assert_eq!(judged(status, code), Verdict::Refused(FULL.to_owned()), "{code}");
    }
    assert!(matches!(judged(501, "NotImplemented"), Verdict::Refused(_)));
    assert!(matches!(judged(413, "RequestEntityTooLarge"), Verdict::Refused(why) if why.contains("larger")));
}

#[test]
fn an_account_graph_keeps_no_mailbox_of_is_no_missing_message_nor_a_refusal_of_one() {
    for code in ["MailboxNotEnabledForRESTAPI", "MailboxNotFound"] {
        assert!(matches!(judged(404, code), Verdict::Unserved(why) if why.contains("no mailbox")), "{code}");
    }
}

#[test]
fn the_most_exact_of_the_codes_graph_gives_is_the_one_that_counts() {
    let answered = |status, body: &str| judge(&Response { body: body.as_bytes().to_vec(), ..answer(status, "") });
    let expired = r#"{"error":{"code":"badRequest","message":"No.","innerError":{"code":"resyncRequired"}}}"#;
    assert_eq!(answered(400, expired), Verdict::Expired);
    let full = r#"{"error":{"code":"accessDenied","message":"No.",
        "innererror":{"code":"generalException","innererror":{"code":"ErrorQuotaExceeded","date":"2026-12-23"}}}}"#;
    assert_eq!(answered(403, full), Verdict::Refused(FULL.to_owned()));
    // One that says no more than its status leaves the word to those it is in.
    let unknown = r#"{"error":{"code":"syncStateNotFound","message":"No.","innerError":{"code":"other"}}}"#;
    assert_eq!(answered(400, unknown), Verdict::Expired);
    let plain = r#"{"error":{"code":"ErrorInvalidRequest","message":"No.","innerError":{"request-id":"1"}}}"#;
    assert_eq!(answered(400, plain), Verdict::Refused("No.".to_owned()));
}

#[test]
fn an_answer_without_graphs_words_refuses_nothing() {
    for status in [400, 403, 404, 451] {
        let bare = Response { body: Vec::new(), ..answer(status, "") };
        assert!(matches!(judge(&bare), Verdict::Unread(_)), "{status}");
    }
}
