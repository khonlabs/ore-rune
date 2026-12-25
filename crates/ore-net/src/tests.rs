use std::io::Cursor;

use super::*;

#[test]
fn a_picture_up_to_the_limit_is_read_whole() {
    let bytes = vec![7; 1024];
    assert_eq!(read_picture(&mut Body::builder().data(bytes.clone())), Ok(bytes));
}

#[test]
fn a_picture_declared_too_large_is_turned_away() {
    // The declared size alone decides: none of these bytes are there to read.
    let body = &mut Body::builder().limit(MAX_PICTURE + 1).data(Vec::new());
    assert_eq!(body.content_length(), Some(MAX_PICTURE + 1));
    assert_eq!(read_picture(body), Err(FetchError::TooLarge));
}

#[test]
fn a_picture_that_runs_past_the_limit_unannounced_stops_there() {
    let endless = Cursor::new(vec![0; usize::try_from(MAX_PICTURE).unwrap() + 1]);
    let body = &mut Body::builder().reader(endless);
    assert_eq!(body.content_length(), None);
    assert_eq!(read_picture(body), Err(FetchError::TooLarge));
}

#[test]
fn only_secure_addresses_are_asked() {
    // Turned away before any connection: `.invalid` names no server at all.
    assert_eq!(Web::new().picture("http://pictures.invalid/logo.png"), Err(FetchError::NotSecure));
}

#[test]
fn a_refusal_says_what_the_server_answered() {
    assert_eq!(FetchError::from(ureq::Error::StatusCode(404)), FetchError::Status(404));
    assert_eq!(FetchError::from(ureq::Error::BodyExceedsLimit(MAX_PICTURE)), FetchError::TooLarge);
    assert_eq!(FetchError::Status(404).to_string(), "the server answered 404");
    assert_eq!(FetchError::TooLarge.to_string(), "larger than Ore reads from the web");
}

#[test]
fn a_person_is_told_who_couldnt_be_reached_and_why_in_a_sentence() {
    let told = |err: ureq::Error| FetchError::from(err).told("Gmail");
    let reset = std::io::Error::other("connection reset by peer");
    assert_eq!(told(ureq::Error::Io(reset)), "Gmail’s answer never came: connection reset by peer.");
    assert_eq!(told(ureq::Error::Timeout(ureq::Timeout::PerRead)), "Gmail’s answer never came: it took too long.");
    assert_eq!(told(ureq::Error::ConnectionFailed), "Ore couldn’t reach Gmail: connection failed.");
    // As when this computer is offline: the system's words, which differ, and no name of a library's before them.
    let offline = Web::new().send(&Request::get("https://gmail.invalid/")).unwrap_err().told("Gmail");
    assert!(offline.starts_with("Ore couldn’t reach Gmail: ") && offline.ends_with('.'), "{offline}");
    assert!(!offline.contains("io: "), "{offline}");
}

#[test]
fn a_request_stopped_before_it_went_is_told_from_one_that_may_have_gone() {
    use std::io::{Error, ErrorKind};
    let unreachable = |err: ureq::Error| matches!(FetchError::from(err), FetchError::Unreachable(_));
    assert!(unreachable(ureq::Error::ConnectionFailed));
    assert!(unreachable(ureq::Error::BadUri("send".to_owned())));
    assert!(unreachable(ureq::Error::TooManyRedirects));

    let unanswered = |err: ureq::Error| matches!(FetchError::from(err), FetchError::Unanswered(_));
    assert!(unanswered(ureq::Error::Io(Error::from(ErrorKind::ConnectionReset))));
    assert!(unanswered(ureq::Error::Io(Error::from(ErrorKind::UnexpectedEof))));
    assert!(unanswered(ureq::Error::Timeout(ureq::Timeout::PerWrite)));
    assert!(unanswered(ureq::Error::Timeout(ureq::Timeout::PerRead)));
    assert!(unanswered(ureq::Error::LargeResponseHeader(2, 1)));
}
