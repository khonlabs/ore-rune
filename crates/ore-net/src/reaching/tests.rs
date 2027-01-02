use std::io::{self, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rustls::{HandshakeKind, ServerConnection, StreamOwned};
use ureq::Agent;
use ureq::tls::TlsConfig;

use crate::testing::private_server;
use crate::{FetchError, Http as _, Request, Web, stream};

/// A server on this computer that does `serve` with the one connection made to it: where it is.
fn server(serve: impl FnOnce(TcpStream) + Send + 'static) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap().to_string();
    (at, thread::spawn(move || serve(listener.accept().unwrap().0)))
}

fn post(url: String) -> Result<u16, FetchError> {
    Web::new().send(&Request::post(url).body("text/plain", "hello")).map(|response| response.status)
}

/// The same with a message of `size` bytes: what came of it, within the time a test waits.
fn post_large(url: String, size: usize) -> Result<u16, FetchError> {
    let (answer, answered) = mpsc::channel();
    thread::spawn(move || {
        let request = Request::post(url).body("message/rfc822", vec![b'a'; size]);
        answer.send(Web::new().send(&request).map(|response| response.status))
    });
    answered.recv_timeout(Duration::from_secs(20)).expect("no one waits for an answer that is here")
}

/// Reads the request [`post`] makes, to its end.
fn read_whole(stream: &mut TcpStream) {
    let mut read = Vec::new();
    while !read.ends_with(b"hello") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        read.extend(byte);
    }
}

/// Reads the start of a request, a megabyte of it.
fn read_some(stream: &mut TcpStream) {
    stream.read_exact(&mut vec![0; 1_000_000]).unwrap();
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
    let (at, serving) = server(|mut stream| read_whole(&mut stream));
    let asked = post(format!("http://{at}/send"));
    assert!(matches!(asked, Err(FetchError::Unanswered(_))), "{asked:?}");
    serving.join().unwrap();
}

#[test]
fn a_request_cut_off_before_it_went_whole_was_not_asked() {
    // The line drops a megabyte into a message whose length said thirty.
    let (at, serving) = server(|mut stream| read_some(&mut stream));
    let asked = post_large(format!("http://{at}/send"), 30_000_000);
    assert!(matches!(asked, Err(FetchError::Unreachable(_))), "{asked:?}");
    serving.join().unwrap();
}

#[test]
fn a_server_that_turns_a_request_down_and_hangs_up_on_the_rest_is_heard() {
    let (at, serving) = server(|mut stream| {
        read_some(&mut stream);
        stream.write_all(b"HTTP/1.1 413 Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    });
    assert_eq!(post_large(format!("http://{at}/send"), 50_000_000), Ok(413));
    serving.join().unwrap();
}

#[test]
fn a_request_turned_down_while_it_goes_is_not_sent_to_its_end() {
    const SIZE: usize = 200_000_000;
    let (at, serving) = server(|mut stream| {
        read_some(&mut stream);
        stream.write_all(b"HTTP/1.1 413 Too Large\r\nContent-Length: 0\r\n\r\n").unwrap();
        let rest = io::copy(&mut stream, &mut io::sink()).unwrap();
        assert!(rest < SIZE as u64 / 2, "{rest} bytes more came for nothing");
    });
    assert_eq!(post_large(format!("http://{at}/send"), SIZE), Ok(413));
    serving.join().unwrap();
}

#[test]
fn a_server_that_takes_a_request_before_it_has_it_all_is_given_the_rest() {
    const SIZE: usize = 50_000_000;
    let (at, serving) = server(|mut stream| {
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut next = [0];
            stream.read_exact(&mut next).unwrap();
            head.extend(next);
        }
        stream.write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\n\r\n").unwrap();
        stream.read_exact(&mut vec![0; SIZE]).unwrap();
        // It hangs up only once the client has: nothing more comes to say the answer is whole.
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
    });
    assert_eq!(post_large(format!("http://{at}/send"), SIZE), Ok(202));
    serving.join().unwrap();
}

#[test]
fn every_connection_an_agent_makes_is_made_private_by_the_one_configuration() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("https://localhost:{}/", listener.local_addr().unwrap().port());
    let (tell, heard) = mpsc::channel();
    thread::spawn(move || {
        let config = private_server();
        for stream in listener.incoming() {
            let mut tls = StreamOwned::new(ServerConnection::new(config.clone()).unwrap(), stream.unwrap());
            let mut asked = Vec::new();
            while !asked.ends_with(b"\r\n\r\n") {
                let mut next = [0];
                tls.read_exact(&mut next).unwrap();
                asked.extend(next);
            }
            tell.send(tls.conn.handshake_kind().unwrap()).unwrap();
            tls.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").unwrap();
            tls.conn.send_close_notify();
            tls.flush().unwrap();
        }
    });
    // The server's certificate, made for these tests, is taken as it is.
    let tls = TlsConfig::builder()
        .disable_verification(true)
        .unversioned_rustls_crypto_provider(stream::cryptography())
        .build();
    let agent = super::agent(Agent::config_builder().tls_config(tls).build());
    let shaken: Vec<HandshakeKind> = (1..=3)
        .map(|patience| {
            let request = agent.get(&at).config().timeout_per_read(Some(Duration::from_secs(10 * patience))).build();
            request.call().unwrap();
            heard.recv().unwrap()
        })
        .collect();
    // The server is known again only by the configuration that met it.
    assert_eq!(shaken, [HandshakeKind::Full, HandshakeKind::Resumed, HandshakeKind::Resumed]);
}
