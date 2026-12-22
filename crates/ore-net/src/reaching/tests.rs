use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::thread::{self, JoinHandle};

use crate::{FetchError, Http as _, Request, Web};

/// A server on this computer that does `serve` with the one connection made to it: where it is.
fn server(serve: impl FnOnce(TcpStream) + Send + 'static) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap().to_string();
    (at, thread::spawn(move || serve(listener.accept().unwrap().0)))
}

fn post(url: String) -> Result<u16, FetchError> {
    Web::new().send(&Request::post(url).body("text/plain", "hello")).map(|response| response.status)
}

#[test]
fn a_server_that_isnt_found_was_never_asked() {
    // As when this computer is offline: `.invalid` names no server at all.
    let asked = post("https://mail.invalid/send".to_owned());
    assert!(matches!(asked, Err(FetchError::Unreachable(_))), "{asked:?}");
}

#[test]
fn a_server_that_proves_itself_to_no_one_was_never_asked() {
    // As a network that wants signing in to answers for every server: not in TLS, or not trusted.
    let (at, serving) = server(|mut stream| {
        stream.read_exact(&mut [0; 5]).unwrap();
        stream.write_all(b"HTTP/1.1 302 Found\r\n\r\n").unwrap();
    });
    let asked = post(format!("https://{at}/send"));
    assert!(matches!(asked, Err(FetchError::Unreachable(_))), "{asked:?}");
    drop(serving);
}

#[test]
fn a_server_that_hangs_up_once_asked_may_have_done_it() {
    let (at, serving) = server(|mut stream| {
        stream.read_exact(&mut [0; 5]).unwrap();
    });
    let asked = post(format!("http://{at}/send"));
    assert!(matches!(asked, Err(FetchError::Unanswered(_))), "{asked:?}");
    serving.join().unwrap();
}
