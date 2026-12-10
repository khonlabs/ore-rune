use super::*;

#[test]
fn a_request_carries_what_it_was_given() {
    let request = Request::post("https://example.com/token")
        .header("Authorization", "Bearer abc")
        .body("application/x-www-form-urlencoded", "a=1");
    assert_eq!(request.method, Method::Post);
    assert_eq!(
        request.headers,
        [("Authorization", "Bearer abc".to_owned()), ("Content-Type", "application/x-www-form-urlencoded".to_owned())]
    );
    assert_eq!(request.body, b"a=1");
}

#[test]
fn only_secure_services_are_asked() {
    // Turned away before any connection: `.invalid` names no server at all.
    assert_eq!(Web::new().send(&Request::get("http://api.invalid/")), Err(FetchError::NotSecure));
}

#[test]
fn plain_http_goes_only_to_this_computer() {
    for local in
        ["http://localhost:11434/v1/models", "http://LOCALHOST/x", "http://127.0.0.1:1234/v1", "http://[::1]:8080/"]
    {
        assert_eq!(route(local), Ok(Route::Local), "{local}");
    }
    for remote in ["http://192.168.1.2/v1", "http://localhost.example.com/", "http://example.com/", "http://[::2]/"] {
        assert_eq!(route(remote), Err(FetchError::NotSecure), "{remote}");
    }
    assert_eq!(route("https://api.openai.com/v1/models"), Ok(Route::Secure));
    assert_eq!(route("HTTPS://localhost/"), Ok(Route::Secure));
}

#[test]
fn a_success_is_any_two_hundred() {
    assert!(Response { status: 204, content_type: None, body: Vec::new() }.is_success());
    assert!(!Response { status: 401, content_type: None, body: Vec::new() }.is_success());
}

/// A service whose answer is these bytes.
struct Fixed(&'static [u8]);

impl Http for Fixed {
    fn send(&self, _: &Request) -> Result<Response, FetchError> {
        Ok(Response { status: 200, content_type: None, body: self.0.to_vec() })
    }
}

#[test]
fn an_answer_is_handed_over_as_it_comes_until_it_ends() {
    let long = vec![b'a'; PIECE + 3];
    let mut heard = Vec::new();
    let mut pieces = 0;
    let done = hand_over(&long[..], &mut |piece| {
        heard.extend_from_slice(piece);
        pieces += 1;
        true
    });
    assert_eq!(done, Ok(()));
    assert_eq!(heard, long);
    assert_eq!(pieces, 2, "no piece is longer than is read at once");
}

#[test]
fn an_answer_is_left_off_once_no_one_listens() {
    let long = vec![b'a'; 3 * PIECE];
    let mut pieces = 0;
    let done = hand_over(&long[..], &mut |_| {
        pieces += 1;
        false
    });
    assert_eq!(done, Ok(()));
    assert_eq!(pieces, 1);
}

#[test]
fn an_answer_that_breaks_off_says_so() {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::ConnectionReset))
        }
    }
    assert!(matches!(hand_over(Broken, &mut |_| true), Err(FetchError::Unanswered(_))));
}

#[test]
fn a_stand_in_hands_its_whole_answer_over_at_once() {
    let mut heard = Vec::new();
    let status = Fixed(b"data: all of it").listen(&Request::get("https://example.com/"), &mut |piece| {
        heard.push(piece.to_vec());
        true
    });
    assert_eq!(status, Ok(200));
    assert_eq!(heard, [b"data: all of it".to_vec()]);
    assert_eq!(Web::new().listen(&Request::get("http://api.invalid/"), &mut |_| true), Err(FetchError::NotSecure));
}
