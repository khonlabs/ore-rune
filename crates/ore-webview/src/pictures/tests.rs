use std::sync::mpsc;

use super::*;

/// An answer, and what it was answered with.
fn answer() -> (Answer, mpsc::Receiver<Reply>) {
    let (sent, replies) = mpsc::channel();
    (Answer::new(move |reply| sent.send(reply).expect("a test listening")), replies)
}

#[test]
fn a_picture_is_answered_once_as_what_it_is() {
    let (answer, replies) = answer();
    answer.picture(" Image/PNG ", b"\x89PNG");
    let reply = replies.try_recv().expect("an answer");
    assert_eq!(
        reply,
        Reply { status: 200, content_type: Some("image/png".to_owned()), policy: None, body: b"\x89PNG".to_vec() }
    );
    assert!(replies.try_recv().is_err(), "answered once");
}

#[test]
fn an_answer_dropped_says_there_is_no_picture() {
    let (answer, replies) = answer();
    drop(answer);
    assert_eq!(replies.try_recv(), Ok(Reply::missing()));
    assert_eq!(Reply::missing().status, 404);
    assert!(replies.try_recv().is_err(), "answered once");
}

#[test]
fn what_isnt_a_picture_written_plainly_is_answered_with_nothing() {
    for mime_type in [
        "text/html",
        "application/octet-stream",
        "image/",
        "image",
        "image/png; charset=x",
        "image/png\r\nContent-Security-Policy: x",
        "image/svg+xml\"",
        "",
    ] {
        assert_eq!(Reply::picture(mime_type, b"bytes"), Reply::missing(), "{mime_type:?}");
    }
    assert_eq!(Reply::picture("image/png", b""), Reply::missing(), "no bytes");
    for mime_type in ["image/jpeg", "image/svg+xml", "image/vnd.microsoft.icon", "image/x-icon"] {
        assert_eq!(Reply::picture(mime_type, b"bytes").status, 200, "{mime_type}");
    }
}

#[test]
fn the_page_is_html_under_its_policy() {
    let reply = Reply::page("<p>Hi</p>", "default-src 'none'".to_owned());
    assert_eq!(reply.status, 200);
    assert_eq!(reply.content_type.as_deref(), Some("text/html; charset=utf-8"));
    assert_eq!(reply.policy.as_deref(), Some("default-src 'none'"));
    assert_eq!(reply.body, b"<p>Hi</p>");
}
