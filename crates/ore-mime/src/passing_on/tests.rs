use std::borrow::Cow;

use super::for_others;

fn handed_on(source: &str) -> String {
    String::from_utf8(for_others(source.as_bytes()).into_owned()).unwrap()
}

#[test]
fn who_a_message_went_to_unseen_and_ores_own_marks_stay_behind() {
    let source = "From: ann@example.com\r\nBcc: boss@example.com,\r\n\tlawyer@example.com,\r\n press@example.com\r\n\
                  To: bob@example.com\r\nX-Ore-Draft-ID: 7f3a\r\nbcc : also@example.com\r\nRESENT-BCC: x@example.com\r\n\
                  x-ore-anything: of\r\n  ours\r\nSubject: Plans\r\n folded\r\n\r\nHello\r\n";
    assert_eq!(
        handed_on(source),
        "From: ann@example.com\r\nTo: bob@example.com\r\nSubject: Plans\r\n folded\r\n\r\nHello\r\n"
    );
    let bare = source.replace("\r\n", "\n");
    assert_eq!(handed_on(&bare), "From: ann@example.com\nTo: bob@example.com\nSubject: Plans\n folded\n\nHello\n");
}

#[test]
fn whatever_else_it_says_stays_byte_for_byte() {
    let source = b"X-Orechid: a flower\r\nX-Bcc-Count: 2\r\nSubject: \xa1\xa2 \r\n\r\n\
                   Bcc: in the text\r\n\r\nX-Ore-Draft-ID: too\r\n\0\r";
    assert!(matches!(for_others(source), Cow::Borrowed(same) if same == source));
    let attached = "Bcc: me@example.com\r\nContent-Type: message/rfc822\r\n\r\nBcc: of another\r\n\r\nHi";
    assert_eq!(handed_on(attached), "Content-Type: message/rfc822\r\n\r\nBcc: of another\r\n\r\nHi");
}

#[test]
fn a_source_that_is_all_header_or_has_none_is_read_too() {
    assert_eq!(handed_on("Subject: Hi\r\nBcc: a@example.com"), "Subject: Hi\r\n");
    assert_eq!(handed_on("Bcc: a@example.com\r\n\r\nHi"), "\r\nHi", "still no header, and the same text");
    for untouched in ["", "\r\nBcc: text", "\nBcc: text", "no field"] {
        assert_eq!(handed_on(untouched), untouched);
    }
}
