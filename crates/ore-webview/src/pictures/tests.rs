use std::sync::mpsc;

use super::*;

/// An answer, and what it was answered with.
fn answer() -> (Answer, mpsc::Receiver<Served>) {
    let (sent, served) = mpsc::channel();
    (Answer::new(move |answer| sent.send(answer).expect("a test listening")), served)
}

/// What `bytes` are answered with.
fn served(bytes: &[u8]) -> Served {
    let (answer, served) = answer();
    answer.picture(bytes);
    served.try_recv().expect("an answer")
}

#[test]
fn a_picture_is_answered_once_as_the_type_its_bytes_are() {
    let (answer, served) = answer();
    answer.picture(b"\x89PNG\r\n\x1a\nrest");
    assert_eq!(
        served.try_recv(),
        Ok(Served::Picture { mime_type: "image/png", bytes: b"\x89PNG\r\n\x1a\nrest".to_vec() })
    );
    assert!(served.try_recv().is_err(), "answered once");
}

#[test]
fn an_answer_dropped_says_there_is_no_picture() {
    let (answer, served) = answer();
    drop(answer);
    assert_eq!(served.try_recv(), Ok(Served::Missing));
    assert!(served.try_recv().is_err(), "answered once");
}

#[test]
fn bytes_that_are_no_picture_are_not_served() {
    assert_eq!(served(b"<html><script>steal()</script>"), Served::Missing);
}

#[test]
fn a_reply_says_what_it_serves() {
    let picture = Reply::from(Served::Picture { mime_type: "image/gif", bytes: b"GIF89a".to_vec() });
    assert_eq!(
        picture,
        Reply { status: 200, content_type: Some("image/gif".to_owned()), policy: None, body: b"GIF89a".to_vec() }
    );
    assert_eq!(Reply::from(Served::Missing), Reply::missing());
    assert_eq!(Reply::missing().status, 404);
    let page = Reply::page("<p>Hi</p>", "default-src 'none'".to_owned());
    assert_eq!(page.status, 200);
    assert_eq!(page.content_type.as_deref(), Some("text/html; charset=utf-8"));
    assert_eq!(page.policy.as_deref(), Some("default-src 'none'"));
    assert_eq!(page.body, b"<p>Hi</p>");
}
