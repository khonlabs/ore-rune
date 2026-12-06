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
