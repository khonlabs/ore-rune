mod private;

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use super::{ConnectError, Hang, Wait, broke, connect, first_to_answer, too_large};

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
fn a_quiet_connection_is_asked_for_a_sign_of_life() {
    let port = local(|mut stream| drop(stream.read_to_end(&mut Vec::new())));
    let plain = connect("127.0.0.1", port).unwrap();
    assert!(socket2::SockRef::from(&plain.tcp).keepalive().unwrap());
}

#[test]
fn a_server_no_one_answers_for_is_unreachable() {
    // Bound and let go at once: nothing listens on that port any more.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    assert!(matches!(connect("127.0.0.1", port), Err(ConnectError::Unreachable(_))));
    assert!(matches!(connect("no-such-server.invalid", 993), Err(ConnectError::Unreachable(_))));
}

#[test]
fn an_address_that_refuses_gives_way_to_the_next_at_once() {
    let nothing = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let there = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let port = local(|_| {});
    let answered = first_to_answer(vec![nothing, there, ([127, 0, 0, 1], port).into()]).unwrap().unwrap();
    assert_eq!(answered.peer_addr().unwrap().port(), port);
    assert!(first_to_answer(vec![nothing]).unwrap().is_err());
    assert!(first_to_answer(Vec::new()).is_none());
}

/// Linux takes no connection where as many wait as a server lets, and says nothing of it: what a
/// network that swallows what is sent to an address looks like.
#[cfg(target_os = "linux")]
#[test]
fn an_address_nothing_answers_at_doesnt_hold_up_the_next() {
    use socket2::{Domain, Socket, Type};
    let full = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
    full.bind(&std::net::SocketAddr::from(([127, 0, 0, 1], 0)).into()).unwrap();
    full.listen(0).unwrap();
    let silent = full.local_addr().unwrap().as_socket().unwrap();
    let _waiting = std::net::TcpStream::connect(silent).unwrap();
    assert!(std::net::TcpStream::connect_timeout(&silent, Duration::from_millis(100)).is_err(), "it is full");

    let (told, answered) = mpsc::channel();
    let port = local(|_| {});
    thread::spawn(move || told.send(first_to_answer(vec![silent, ([127, 0, 0, 1], port).into()]).unwrap().unwrap()));
    let answered = answered.recv_timeout(Duration::from_secs(5)).expect("long before the first is given up on");
    assert_eq!(answered.peer_addr().unwrap().port(), port);
}

#[test]
fn a_server_that_doesnt_speak_tls_isnt_trusted() {
    let port = local(|mut stream| {
        // Ore's TLS hello, whole: a server that hangs up with some of it unheard resets the
        // connection, and on Windows the reset can reach Ore before the greeting does.
        let mut header = [0; 5];
        stream.read_exact(&mut header).unwrap();
        let mut hello = vec![0; usize::from(u16::from_be_bytes([header[3], header[4]]))];
        stream.read_exact(&mut hello).unwrap();
        // An IMAP greeting where the server's TLS hello should be, and the connection kept until
        // Ore lets it go.
        stream.write_all(b"* OK IMAP4rev1 ready, in the clear\r\n").unwrap_or_default();
        stream.read_to_end(&mut Vec::new()).unwrap_or_default();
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
fn a_server_that_stops_partway_through_tls_is_unreachable() {
    let port = local(|mut stream| {
        // Ore's TLS hello, whole: a record's header says how long it is.
        let mut header = [0; 5];
        stream.read_exact(&mut header).unwrap();
        let mut hello = vec![0; usize::from(u16::from_be_bytes([header[3], header[4]]))];
        stream.read_exact(&mut hello).unwrap();
        // The start of the server's TLS hello, and then nothing: the connection closes.
        stream.write_all(&[0x16, 0x03, 0x03, 0x00, 0x40, 0x02, 0x00]).unwrap();
    });
    let secured = connect("localhost", port).unwrap().secure();
    let closed = ConnectError::Unreachable("The server closed the connection mid-answer.".to_owned());
    assert_eq!(secured.map(drop), Err(closed));
}

#[test]
fn a_server_that_never_finishes_tls_is_let_go_once_it_has_kept_quiet_too_long() {
    // A server that takes Ore's TLS hello, says nothing, and listens until Ore goes.
    let port = local(|mut stream| {
        stream.read_to_end(&mut Vec::new()).unwrap_or_default();
    });
    let plain = connect("localhost", port).unwrap();
    plain.wait_up_to(Some(Duration::from_millis(50))).unwrap();
    let quiet = ConnectError::Unreachable("The server took too long to answer.".to_owned());
    assert_eq!(plain.secure().map(drop), Err(quiet));
}

#[test]
fn what_went_wrong_reads_as_a_sentence() {
    let untrusted = ConnectError::Untrusted("unknown issuer".to_owned());
    assert_eq!(untrusted.to_string(), "The connection to the server couldn’t be made private: unknown issuer");
    let unreachable = ConnectError::Unreachable("connection refused".to_owned());
    assert_eq!(unreachable.to_string(), "The server couldn’t be reached: connection refused");
}

#[test]
fn a_connection_can_be_told_how_long_to_wait() {
    // A server that says nothing, and listens until Ore goes.
    let port = local(|mut stream| {
        stream.read_to_end(&mut Vec::new()).unwrap_or_default();
    });
    let mut plain = connect("127.0.0.1", port).unwrap();
    plain.wait_up_to(Some(Duration::from_millis(50))).unwrap();
    let error = plain.read(&mut [0; 1]).unwrap_err();
    assert_eq!(broke(&error), "The server took too long to answer.");
}

#[test]
fn a_broken_connection_reads_as_a_sentence() {
    let closed = io::Error::from(io::ErrorKind::UnexpectedEof);
    assert_eq!(broke(&closed), "The server closed the connection mid-answer.");
    let reset = io::Error::new(io::ErrorKind::ConnectionReset, "reset by peer");
    assert_eq!(broke(&reset), "The connection to the server broke: reset by peer");
}

#[test]
fn a_connection_hung_up_from_another_thread_stops_waiting_at_once() {
    // A server that says nothing, and listens until Ore goes.
    let port = local(|mut stream| {
        stream.read_to_end(&mut Vec::new()).unwrap_or_default();
    });
    let mut plain = connect("127.0.0.1", port).unwrap();
    plain.wait_up_to(Some(Duration::from_secs(600))).unwrap();
    let handle = plain.hang_up_handle().unwrap();
    let waiting = thread::spawn(move || plain.read(&mut [0; 1]));
    handle.hang_up();
    let read = waiting.join().unwrap();
    assert!(matches!(read, Ok(0) | Err(_)), "the wait ended without the server: {read:?}");
    handle.hang_up();
}

#[test]
fn a_message_too_large_says_by_how_much() {
    for (size, limit, why) in [
        (31_200_000, 25_000_000, "The message is 31 MB, more than the 25 MB the server takes."),
        (9_960_000, 2_500_000, "The message is 10 MB, more than the 2.5 MB the server takes."),
        (36_700_160, 35_882_577, "The message is 37 MB, more than the 36 MB the server takes."),
        (25_100_000, 25_000_000, "The message is a little larger than the 25 MB the server takes."),
    ] {
        assert_eq!(too_large(size, limit), why);
    }
}
