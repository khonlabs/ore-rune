use std::io::Write as _;
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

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

/// A service on this computer that takes a connection at a time and answers each request on it
/// with an empty success, keeping it open for the next: where it is, and how many it took.
fn keeping_connections() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}/", listener.local_addr().unwrap());
    let taken = Arc::new(AtomicUsize::new(0));
    let counted = taken.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            counted.fetch_add(1, Ordering::SeqCst);
            thread::spawn(move || {
                let mut stream = stream.unwrap();
                let mut asked = Vec::new();
                let mut piece = [0; 1024];
                while let Ok(read @ 1..) = stream.read(&mut piece) {
                    asked.extend_from_slice(&piece[..read]);
                    if asked.ends_with(b"\r\n\r\n") {
                        asked.clear();
                        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").unwrap();
                    }
                }
            });
        }
    });
    (at, taken)
}

#[test]
fn a_connection_is_kept_for_the_next_request_until_it_is_let_go() {
    let (at, taken) = keeping_connections();
    let web = Web::new();
    for _ in 0..2 {
        assert!(web.send(&Request::get(&at)).unwrap().is_success());
    }
    assert_eq!(taken.load(Ordering::SeqCst), 1, "one connection for both");
    web.let_go();
    assert!(web.send(&Request::get(&at)).unwrap().is_success());
    assert_eq!(taken.load(Ordering::SeqCst), 2, "another: the first may have died with the way it went");
}

#[test]
fn a_service_that_keeps_quiet_for_longer_than_a_request_lets_it_is_given_up() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let request = Request {
        quiet: Duration::from_millis(100),
        ..Request::get(format!("http://{}/", listener.local_addr().unwrap()))
    };
    let (answer, answered) = mpsc::channel();
    thread::spawn(move || answer.send(Web::new().send(&request)));
    let answered = answered.recv_timeout(Duration::from_secs(10)).expect("it is given up");
    assert!(matches!(answered, Err(FetchError::Unanswered(_))), "it may have had the request: {answered:?}");
}

#[test]
fn a_request_lets_its_service_keep_quiet_as_long_as_what_it_asks_takes() {
    let request = Request::post("https://example.com/");
    assert!(request.quiet <= Duration::from_secs(60), "an account's work waits behind it");
    assert_eq!(request.clone().body("text/plain", "short").quiet, request.quiet);
    assert_eq!(request.clone().body("message/rfc822", vec![b'a'; LIGHT + 1]).quiet, TAKING_IN);
    let patient = request.quiet_for(THINKING);
    assert_eq!(patient.quiet, Duration::from_secs(5 * 60), "a model thinks before it answers");
    assert_eq!(patient.body("message/rfc822", vec![b'a'; LIGHT + 1]).quiet, THINKING, "never less than it had");
}
