use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread;

use super::{ConnectError, connect};

/// A server on this computer that runs `serve` on the one connection it takes: its port.
fn local(serve: impl FnOnce(std::net::TcpStream) + Send + 'static) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve(stream);
    });
    port
}

#[test]
fn a_plain_connection_carries_what_each_side_says() {
    let port = local(|mut stream| {
        stream.write_all(b"* OK ready\r\n").unwrap();
        let mut line = String::new();
        BufReader::new(stream.try_clone().unwrap()).read_line(&mut line).unwrap();
        stream.write_all(format!("heard {line}").as_bytes()).unwrap();
    });
    let mut plain = connect("127.0.0.1", port).unwrap();
    let mut greeting = [0; 12];
    plain.read_exact(&mut greeting).unwrap();
    assert_eq!(&greeting, b"* OK ready\r\n");
    plain.write_all(b"a1 NOOP\r\n").unwrap();
    let mut heard = String::new();
    plain.read_to_string(&mut heard).unwrap();
    assert_eq!(heard, "heard a1 NOOP\r\n");
}

#[test]
fn a_server_no_one_answers_for_is_unreachable() {
    // Bound and let go at once: nothing listens on that port any more.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    assert!(matches!(connect("127.0.0.1", port), Err(ConnectError::Unreachable(_))));
    assert!(matches!(connect("no-such-server.invalid", 993), Err(ConnectError::Unreachable(_))));
}

#[test]
fn a_server_that_doesnt_speak_tls_isnt_trusted() {
    let port = local(|mut stream| {
        let mut hello = [0; 5];
        stream.read_exact(&mut hello).unwrap();
        // An IMAP greeting where the server's TLS hello should be.
        stream.write_all(b"* OK IMAP4rev1 ready, in the clear\r\n").unwrap_or_default();
    });
    let secured = connect("localhost", port).unwrap().secure();
    assert!(matches!(secured, Err(ConnectError::Untrusted(_))), "{secured:?}");
}

#[test]
fn a_connection_that_breaks_before_tls_is_unreachable_not_untrusted() {
    let port = local(drop);
    let secured = connect("localhost", port).unwrap().secure();
    assert!(matches!(secured, Err(ConnectError::Unreachable(_))), "{secured:?}");
}

#[test]
fn what_went_wrong_reads_as_a_sentence() {
    let untrusted = ConnectError::Untrusted("unknown issuer".to_owned());
    assert_eq!(untrusted.to_string(), "The connection to the server couldn’t be made private: unknown issuer");
    let unreachable = ConnectError::Unreachable("connection refused".to_owned());
    assert_eq!(unreachable.to_string(), "The server couldn’t be reached: connection refused");
}
